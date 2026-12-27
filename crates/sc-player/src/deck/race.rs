use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use sc_model::{StorageState, Track};
use tokio::sync::Notify;
use tokio::task::{JoinError, JoinHandle};

use super::copy::Copies;
use super::job::{Fetched, Job, Loader, SUPERSEDED};
use super::run::Msg;
use super::text::no_stream;

#[derive(Clone)]
pub(crate) struct Race {
    pub after: Duration,
    pub now: Arc<Notify>,
    pub storage: Arc<AtomicBool>,
    pub allowed: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Stage {
    Idle,
    Searching,
    Copy(String),
    Lost,
}

struct Copied {
    fetched: Fetched,
    existed: bool,
}

type CopyTask = JoinHandle<Result<Copied, String>>;

impl Race {
    pub(crate) fn may_start(&self, copies: &Copies, track: &Track) -> bool {
        !self.storage.load(Ordering::Relaxed)
            && !stored(track)
            && copies.may_use(track, self.allowed)
    }
}

impl Loader {
    pub(crate) async fn race(&self, job: &Job, race: &Race) -> Result<Fetched, String> {
        let track = &job.track;
        let mut original = self.spawn_open_playback(track);
        let mut copy: Option<CopyTask> = None;
        let mut started = false;
        let mut failure: Option<String> = None;
        let timer = tokio::time::sleep(race.after);
        tokio::pin!(timer);
        loop {
            tokio::select! {
                done = &mut original, if failure.is_none() => match flatten(done) {
                    Ok(source) => {
                        if let Some(task) = copy {
                            self.drop_loser(task);
                        }
                        return Ok(Fetched { file: track.clone(), source, hit: false });
                    }
                    Err(error) => {
                        if no_stream(&error) {
                            self.copies.mark_no_stream(&track.urn);
                        }
                        if copy.is_none() {
                            return Err(error);
                        }
                        failure = Some(error);
                    }
                },
                () = &mut timer, if !started => {
                    started = true;
                    copy = self.start_copy(job, race);
                }
                () = race.now.notified(), if !started => {
                    started = true;
                    copy = self.start_copy(job, race);
                }
                done = finish(&mut copy), if copy.is_some() => match done {
                    Ok(copied) => return Ok(copied.fetched),
                    Err(error) => {
                        tracing::info!(urn = %track.urn, "[Deck] copy race lost: {error}");
                        copy = None;
                        self.copies.drop_copy(&track.urn);
                        self.send(Msg::Race { epoch: job.epoch, stage: Stage::Lost });
                        if let Some(error) = failure.take() {
                            return Err(error);
                        }
                    }
                },
            }
        }
    }

    fn start_copy(&self, job: &Job, race: &Race) -> Option<CopyTask> {
        if !self.current(job.epoch) || !race.may_start(&self.copies, &job.track) {
            self.send(Msg::Race {
                epoch: job.epoch,
                stage: Stage::Lost,
            });
            return None;
        }
        self.send(Msg::Race {
            epoch: job.epoch,
            stage: Stage::Searching,
        });
        let loader = self.clone();
        let track = job.track.clone();
        let epoch = job.epoch;
        Some(tokio::spawn(async move {
            let Some(player) = loader.player.upgrade() else {
                return Err(SUPERSEDED.into());
            };
            let copy = loader
                .copies
                .find(&player, &track)
                .await
                .ok_or_else(|| "no other upload of this song".to_string())?;
            drop(player);
            tracing::info!(urn = %track.urn, copy = %copy.urn, "[Deck] racing a copy");
            loader.send(Msg::Race {
                epoch,
                stage: Stage::Copy(copy.urn.clone()),
            });
            let existed = loader
                .cache
                .upgrade()
                .is_some_and(|cache| cache.get_cache_entry(&copy.urn).is_some());
            let source = loader.open_playback(&copy).await?;
            Ok(Copied {
                fetched: Fetched {
                    file: copy,
                    source,
                    hit: false,
                },
                existed,
            })
        }))
    }

    fn drop_loser(&self, task: CopyTask) {
        let cache = self.cache.clone();
        tokio::spawn(async move {
            if let Ok(Ok(copied)) = task.await {
                let urn = copied.fetched.file.urn.clone();
                let existed = copied.existed;
                drop(copied);
                if !existed && let Some(cache) = cache.upgrade() {
                    cache.remove_cached(&urn);
                }
            }
        });
    }
}

async fn finish(copy: &mut Option<CopyTask>) -> Result<Copied, String> {
    match copy {
        Some(task) => flatten(task.await),
        None => std::future::pending().await,
    }
}

fn flatten<T>(done: Result<Result<T, String>, JoinError>) -> Result<T, String> {
    done.map_err(|error| error.to_string())?
}

fn stored(track: &Track) -> bool {
    track
        .scd_meta
        .as_ref()
        .is_some_and(|meta| meta.storage_state == StorageState::Ok)
}

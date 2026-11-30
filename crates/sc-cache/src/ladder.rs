use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use tokio::sync::{Notify, OnceCell, OwnedSemaphorePermit};

use crate::bases::tier_url;
use crate::cache::Cache;
use crate::meta::PlaybackQuality;
use crate::progress::Reporter;
use crate::race::RaceJob;
use crate::sources::direct::Candidate;
use crate::storage::StorageJob;

const HQ_ANON_BACKUP: Duration = Duration::from_secs(15);
const UPPER_TIERS: [PlaybackQuality; 2] = [PlaybackQuality::Uq, PlaybackQuality::Hq];

pub(crate) struct Ladder<'a> {
    pub target_dir: &'a Path,
    pub reporter: &'a Reporter,
    pub urls: &'a [String],
    pub download_urls: &'a [String],
    pub storage_urls: &'a [String],
    pub session_id: Option<&'a str>,
    pub wanted: PlaybackQuality,
    pub stored: PlaybackQuality,
    pub above: Option<PlaybackQuality>,
    pub background: Option<&'a Notify>,
    pub bulk: bool,
}

pub(crate) struct Climb<'a> {
    pub ladder: &'a Ladder<'a>,
    pub storage: &'a StorageJob<'a>,
    pub candidates: &'a [OnceCell<Vec<Candidate>>; 3],
    pub receiving: &'a AtomicBool,
    pub turn_taken: &'a Notify,
    pub start: Instant,
}

impl Climb<'_> {
    fn candidates_at(&self, tier: PlaybackQuality) -> &OnceCell<Vec<Candidate>> {
        &self.candidates[usize::from(tier.rank())]
    }
}

pub(crate) fn upper_tiers(wanted: PlaybackQuality, above: PlaybackQuality) -> Vec<PlaybackQuality> {
    UPPER_TIERS
        .into_iter()
        .filter(|tier| tier.rank() <= wanted.rank() && tier.rank() > above.rank())
        .collect()
}

fn download_urls_at(urls: &[String], tier: PlaybackQuality) -> Vec<String> {
    match tier {
        PlaybackQuality::Uq => Vec::new(),
        PlaybackQuality::Hq | PlaybackQuality::Sq => {
            urls.iter().map(|url| tier_url(url, tier)).collect()
        }
    }
}

pub(crate) async fn silent_too_long(climb: &Climb<'_>) {
    if climb.ladder.background.is_some() {
        climb.turn_taken.notified().await;
    }
    tokio::time::sleep(HQ_ANON_BACKUP).await;
}

impl Cache {
    pub(crate) async fn climb(&self, ladder: Ladder<'_>) -> Result<PathBuf, String> {
        let tiers = upper_tiers(ladder.wanted, ladder.above.unwrap_or(PlaybackQuality::Sq));
        let start = Instant::now();
        let storage = self.storage_job(
            ladder.target_dir,
            ladder.reporter,
            ladder.storage_urls,
            ladder.stored,
            start,
        );
        let candidates = Default::default();
        let receiving = AtomicBool::new(false);
        let turn_taken = Notify::new();
        let climb = Climb {
            ladder: &ladder,
            storage: &storage,
            candidates: &candidates,
            receiving: &receiving,
            turn_taken: &turn_taken,
            start,
        };
        let upper = self.climb_upper(&climb, &tiers);
        if ladder.above.is_some() {
            return upper.await;
        }
        let storage_in_upper = tiers.iter().any(|tier| ladder.stored.rank() >= tier.rank());
        let lower = self.climb_sq(&climb, !storage_in_upper);
        if tiers.is_empty() {
            return lower.await;
        }
        self.with_backup(&climb, upper, lower).await
    }

    pub(crate) async fn climb_upper(
        &self,
        climb: &Climb<'_>,
        tiers: &[PlaybackQuality],
    ) -> Result<PathBuf, String> {
        let mut storage_tried = false;
        let mut turn = None;
        let mut last_err = String::from("no tier above sq asked");
        let session_id = climb.ladder.session_id;
        for &tier in tiers {
            if !storage_tried && climb.ladder.stored.rank() >= tier.rank() {
                storage_tried = true;
                if let Some(path) = self.try_storage_stream(climb.storage).await {
                    return Ok(path);
                }
            }
            if turn.is_none() && !self.refuses(tier, session_id) {
                turn = Some(self.streaming_turn(climb).await);
            }
            if self.refuses(tier, session_id) {
                last_err = format!("{}: refused", tier.label());
                continue;
            }
            match self.streaming_at(climb, tier).await {
                Ok(path) => return Ok(path),
                Err(error) => last_err = format!("{}: {error}", tier.label()),
            }
        }
        Err(last_err)
    }

    async fn streaming_turn(&self, climb: &Climb<'_>) -> Option<OwnedSemaphorePermit> {
        let turn = match climb.ladder.background {
            Some(playback_joined) => {
                self.background_turn(playback_joined, climb.ladder.bulk)
                    .await
            }
            None => None,
        };
        climb.turn_taken.notify_one();
        turn
    }

    async fn climb_sq(&self, climb: &Climb<'_>, with_storage: bool) -> Result<PathBuf, String> {
        let ladder = climb.ladder;
        let mut anon_err = None;
        match self
            .try_anon(ladder.target_dir, ladder.reporter, climb.start)
            .await
        {
            Ok(Some(path)) => return Ok(path),
            Ok(None) => {}
            Err(error) => anon_err = Some(format!("anon: {error}")),
        }
        if with_storage && let Some(path) = self.try_storage_stream(climb.storage).await {
            return Ok(path);
        }
        self.streaming_at(climb, PlaybackQuality::Sq)
            .await
            .map_err(|error| match anon_err {
                Some(anon) => format!("{anon}; {error}"),
                None => error,
            })
    }

    async fn streaming_at(
        &self,
        climb: &Climb<'_>,
        tier: PlaybackQuality,
    ) -> Result<PathBuf, String> {
        let ladder = climb.ladder;
        let download_urls = download_urls_at(ladder.download_urls, tier);
        if download_urls.is_empty() && ladder.urls.is_empty() {
            return Err("no stream URLs provided".into());
        }
        let job = RaceJob {
            target_dir: ladder.target_dir,
            reporter: ladder.reporter,
            session_id: ladder.session_id,
            quality: tier,
            start: climb.start,
            receiving: climb.receiving,
            candidates: climb.candidates_at(tier),
        };
        self.race_direct_and_api(&job, &download_urls, ladder.urls)
            .await
    }

    async fn with_backup(
        &self,
        climb: &Climb<'_>,
        primary: impl Future<Output = Result<PathBuf, String>>,
        backup: impl Future<Output = Result<PathBuf, String>>,
    ) -> Result<PathBuf, String> {
        tokio::pin!(primary);
        tokio::pin!(backup);
        let finished = tokio::select! {
            res = &mut primary => Some(res),
            () = silent_too_long(climb) => None,
        };
        match finished {
            Some(Ok(path)) => Ok(path),
            Some(Err(_)) => backup.await,
            None if climb.receiving.load(Ordering::Relaxed) => match primary.await {
                Ok(path) => Ok(path),
                Err(_) => backup.await,
            },
            None => {
                tracing::info!(
                    "[TrackCache] quality sources still silent for {}, starting sq alongside",
                    climb.ladder.reporter.urn()
                );
                tokio::select! {
                    res = &mut primary => match res {
                        Ok(path) => Ok(path),
                        Err(_) => backup.await,
                    },
                    res = &mut backup => match res {
                        Ok(path) => Ok(path),
                        Err(error) => primary.await.map_err(|_| error),
                    },
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::fixture;

    fn labels(tiers: Vec<PlaybackQuality>) -> Vec<&'static str> {
        tiers.into_iter().map(PlaybackQuality::label).collect()
    }

    fn ladder<'a>(
        dir: &'a Path,
        reporter: &'a Reporter,
        session_id: Option<&'a str>,
        background: Option<&'a Notify>,
    ) -> Ladder<'a> {
        Ladder {
            target_dir: dir,
            reporter,
            urls: &[],
            download_urls: &[],
            storage_urls: &[],
            session_id,
            wanted: PlaybackQuality::Hq,
            stored: PlaybackQuality::Sq,
            above: None,
            background,
            bulk: false,
        }
    }

    fn climb<'a>(
        ladder: &'a Ladder<'a>,
        storage: &'a StorageJob<'a>,
        candidates: &'a [OnceCell<Vec<Candidate>>; 3],
        receiving: &'a AtomicBool,
        turn_taken: &'a Notify,
    ) -> Climb<'a> {
        Climb {
            ladder,
            storage,
            candidates,
            receiving,
            turn_taken,
            start: Instant::now(),
        }
    }

    fn empty_storage<'a>(dir: &'a Path, reporter: &'a Reporter) -> StorageJob<'a> {
        StorageJob {
            target_dir: dir,
            reporter,
            urls: Vec::new(),
            quality: PlaybackQuality::Sq,
            start: Instant::now(),
        }
    }

    #[test]
    fn the_ladder_starts_at_the_asked_tier_and_stops_above_the_floor() {
        use PlaybackQuality::{Hq, Sq, Uq};
        assert_eq!(labels(upper_tiers(Uq, Sq)), ["uq", "hq"]);
        assert_eq!(labels(upper_tiers(Hq, Sq)), ["hq"]);
        assert!(upper_tiers(Sq, Sq).is_empty());
        assert_eq!(labels(upper_tiers(Uq, Hq)), ["uq"]);
        assert!(upper_tiers(Hq, Hq).is_empty());
    }

    #[test]
    fn a_download_ask_names_its_tier_and_uq_skips_download() {
        use PlaybackQuality::{Hq, Sq, Uq};
        let urls = ["https://api.example/download/soundcloud%3Atracks%3A1".to_string()];
        assert_eq!(
            download_urls_at(&urls, Hq),
            ["https://api.example/download/soundcloud%3Atracks%3A1?hq=true&quality=hq"]
        );
        assert_eq!(
            download_urls_at(&urls, Sq),
            ["https://api.example/download/soundcloud%3Atracks%3A1?quality=sq"]
        );
        assert!(download_urls_at(&urls, Uq).is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn a_queued_background_climb_counts_silence_only_from_its_turn() {
        let rig = fixture("ladder-silence");
        let reporter = Reporter::new(rig.cache.downloads.clone(), "soundcloud:tracks:1");
        let playback_joined = Notify::new();
        let ladder = ladder(Path::new("."), &reporter, None, Some(&playback_joined));
        let storage = empty_storage(ladder.target_dir, &reporter);
        let turn_taken = Notify::new();
        let candidates = Default::default();
        let receiving = AtomicBool::new(false);
        let climb = climb(&ladder, &storage, &candidates, &receiving, &turn_taken);

        let silence = silent_too_long(&climb);
        tokio::pin!(silence);
        let queued = tokio::time::timeout(HQ_ANON_BACKUP * 4, &mut silence).await;
        assert!(queued.is_err());
        turn_taken.notify_one();
        let early = tokio::time::timeout(HQ_ANON_BACKUP / 2, &mut silence).await;
        assert!(early.is_err());
        let silent = tokio::time::timeout(HQ_ANON_BACKUP, &mut silence).await;
        assert!(silent.is_ok());
    }

    #[tokio::test]
    async fn a_refused_tier_does_not_wait_for_the_background_turn() {
        let rig = fixture("ladder-refused");
        let cache = &rig.cache;
        let nobody_joins = Notify::new();
        let held = cache.background_turn(&nobody_joins, false).await;
        assert!(held.is_some());
        cache.note_refused(PlaybackQuality::Hq, Some("s1"), Duration::from_secs(60));

        let reporter = Reporter::new(cache.downloads.clone(), "soundcloud:tracks:1");
        let ladder = ladder(rig.dir.path(), &reporter, Some("s1"), Some(&nobody_joins));
        let storage = empty_storage(ladder.target_dir, &reporter);
        let candidates = Default::default();
        let receiving = AtomicBool::new(false);
        let turn_taken = Notify::new();
        let climb = climb(&ladder, &storage, &candidates, &receiving, &turn_taken);

        let upper = cache.climb_upper(&climb, &[PlaybackQuality::Hq]);
        let climbed = tokio::time::timeout(Duration::from_secs(1), upper).await;
        assert_eq!(climbed.unwrap().unwrap_err(), "hq: refused");
    }
}

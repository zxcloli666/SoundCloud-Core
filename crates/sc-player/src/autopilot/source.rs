use sc_api::ApiError;
use sc_model::Track;

use crate::autopilot::fetch;
use crate::player::Player;
use crate::recommend::{WaveAsk, WaveSeed};

pub(crate) const LIKES_PAGE: usize = 50;
pub(crate) const PLAYLIST_PAGE: usize = 200;
const WAVE_PAGE: usize = 20;

pub(crate) enum Source {
    Pages {
        path: String,
        size: usize,
        page: usize,
        done: bool,
    },
    Superlikes {
        link: Option<String>,
    },
    Shuffled {
        all: All,
        buffer: Option<Vec<Track>>,
        pos: usize,
    },
    Wave {
        seed: String,
        cursor: Option<String>,
        done: bool,
    },
}

pub(crate) enum All {
    Likes,
    Playlist(String),
    Superlikes,
}

impl Source {
    pub fn pages(path: String, size: usize, loaded: usize) -> Self {
        Source::Pages {
            path,
            size,
            page: loaded / size,
            done: false,
        }
    }

    pub fn superlikes(loaded: usize) -> Self {
        Source::Superlikes {
            link: Some(fetch::superlikes_link(loaded, LIKES_PAGE)),
        }
    }

    pub fn shuffled(all: All) -> Self {
        Source::Shuffled {
            all,
            buffer: None,
            pos: 0,
        }
    }

    pub fn wave(seed: String) -> Self {
        Source::Wave {
            seed,
            cursor: None,
            done: false,
        }
    }

    pub async fn next(&mut self, player: &Player) -> Result<Vec<Track>, ApiError> {
        let api = &player.0.api;
        match self {
            Source::Pages {
                path,
                size,
                page,
                done,
            } => {
                if *done {
                    return Ok(Vec::new());
                }
                let (batch, more) = fetch::page(api, path, *size, *page).await?;
                *page += 1;
                *done = !more || batch.is_empty();
                Ok(batch)
            }
            Source::Superlikes { link } => {
                let Some(current) = link.clone() else {
                    return Ok(Vec::new());
                };
                let (batch, next) = fetch::superlikes(api, &current).await?;
                *link = next;
                Ok(batch)
            }
            Source::Shuffled { all, buffer, pos } => {
                if buffer.is_none() {
                    let everything = everything(player, all).await?;
                    let mut rest: Vec<Track> = everything
                        .into_iter()
                        .filter(|track| !player.queued(&track.urn))
                        .collect();
                    fastrand::shuffle(&mut rest);
                    *buffer = Some(rest);
                }
                let buffer = buffer.get_or_insert_with(Vec::new);
                let end = (*pos + LIKES_PAGE).min(buffer.len());
                let chunk = buffer[*pos..end].to_vec();
                *pos = end;
                Ok(chunk)
            }
            Source::Wave { seed, cursor, done } => {
                if *done {
                    return Ok(Vec::new());
                }
                let ask = WaveAsk {
                    seed: WaveSeed::Track(seed.clone()),
                    cursor: cursor.clone(),
                    limit: WAVE_PAGE,
                    moments: false,
                };
                let batch = player.wave(ask).await;
                *cursor = Some(batch.cursor).filter(|cursor| !cursor.is_empty());
                *done = cursor.is_none();
                Ok(batch.tracks)
            }
        }
    }
}

pub(crate) async fn everything(player: &Player, all: &All) -> Result<Vec<Track>, ApiError> {
    let api = &player.0.api;
    match all {
        All::Likes => {
            let feed = player.inputs().all_likes.clone();
            match feed {
                Some(feed) => feed().await,
                None => fetch::all_pages(api, fetch::LIKES_PATH).await,
            }
        }
        All::Playlist(urn) => fetch::all_pages(api, &fetch::playlist_path(urn)).await,
        All::Superlikes => fetch::all_superlikes(api, LIKES_PAGE).await,
    }
}

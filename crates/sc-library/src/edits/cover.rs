use std::time::Duration;

use sc_api::{ApiError, Call};
use sc_model::Playlist;
use sc_rpc::RpcError;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::task::AbortHandle;
use tokio::time::Instant;
use ts_rs::TS;

use crate::keys::{ListKey, segment};
use crate::library::Library;

pub const COVER_FAMILY: &str = "cover_change:";

const UPLOAD_TIMEOUT: Duration = Duration::from_secs(60);
const QUIET: [u16; 6] = [400, 404, 413, 415, 422, 503];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum CoverPhase {
    Sending,
    Syncing,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum CoverProblem {
    TooSmall,
    TooLarge,
    Unsupported,
    Unreadable,
    NotSaved,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(optional_fields = nullable)]
pub struct CoverChange {
    pub phase: CoverPhase,
    pub problem: Option<CoverProblem>,
}

pub(crate) struct CoverJob {
    seq: u64,
    image: String,
    before: Option<String>,
    failed: bool,
    look: Option<AbortHandle>,
}

impl Library {
    pub async fn send_cover(&self, playlist: &str, image: String) -> Result<(), RpcError> {
        if image.trim().is_empty() {
            return Err(RpcError::new("empty_image", "the cover image is empty"));
        }
        let before = self
            .0
            .entities
            .playlist(playlist)
            .and_then(|entity| entity.artwork_url);
        let seq = {
            let mut edits = self.edits();
            let seq = edits.next();
            if let Some(look) = edits
                .covers
                .get_mut(playlist)
                .and_then(|job| job.look.take())
            {
                look.abort();
            }
            edits.covers.insert(
                playlist.to_string(),
                CoverJob {
                    seq,
                    image: image.clone(),
                    before,
                    failed: false,
                    look: None,
                },
            );
            seq
        };
        self.cover_phase(playlist, CoverPhase::Sending, None);
        let path = format!("/playlists/{}/artwork", segment(playlist));
        let call = Call::put(path)
            .json(&json!({ "image_data": image }))
            .silent(&QUIET)
            .timeout(UPLOAD_TIMEOUT);
        let result: Result<Option<serde_json::Value>, ApiError> = self.0.api.call(call).await;
        if result.is_ok() {
            self.note_write(&format!("/playlists/{}/artwork", segment(playlist)));
        }
        let mut edits = self.edits();
        let Some(job) = edits.covers.get_mut(playlist).filter(|job| job.seq == seq) else {
            return Ok(());
        };
        match result {
            Ok(body) => {
                let immediate = body
                    .as_ref()
                    .and_then(|value| value.get("artwork_url").and_then(|v| v.as_str()))
                    .map(str::trim)
                    .filter(|url| !url.is_empty())
                    .map(str::to_owned);
                if let Some(artwork_url) = immediate {
                    edits.covers.remove(playlist);
                    drop(edits);
                    self.0.entities.update_playlist(playlist, |entity| {
                        entity.artwork_url = Some(artwork_url);
                    });
                    self.0.covers.remove(playlist);
                    self.invalidate(|key| match key {
                        ListKey::Playlist { urn } => urn == playlist,
                        ListKey::MyPlaylists | ListKey::UserPlaylists { .. } => true,
                        _ => false,
                    });
                    return Ok(());
                }
                job.look = Some(self.look_for_cover(playlist.to_string(), seq));
                drop(edits);
                self.cover_phase(playlist, CoverPhase::Syncing, None);
                Ok(())
            }
            Err(error) => {
                job.failed = true;
                drop(edits);
                let problem = problem_of(&error);
                self.cover_phase(playlist, CoverPhase::Failed, Some(problem));
                Err(RpcError::new("cover_failed", error.to_string()))
            }
        }
    }

    pub async fn retry_cover(&self, playlist: &str) -> Result<(), RpcError> {
        let image = self
            .edits()
            .covers
            .get(playlist)
            .filter(|job| job.failed)
            .map(|job| job.image.clone());
        match image {
            Some(image) => self.send_cover(playlist, image).await,
            None => Ok(()),
        }
    }

    pub fn drop_cover(&self, playlist: &str) {
        let job = self.edits().covers.remove(playlist);
        if let Some(look) = job.and_then(|job| job.look) {
            look.abort();
        }
        self.0.covers.remove(playlist);
    }

    fn cover_phase(&self, playlist: &str, phase: CoverPhase, problem: Option<CoverProblem>) {
        self.0.covers.set(playlist, CoverChange { phase, problem });
    }

    fn look_for_cover(&self, playlist: String, seq: u64) -> AbortHandle {
        let weak = self.weak();
        let generation = self.generation();
        let timing = self.0.timing.clone();
        let task = self.0.runtime.spawn(async move {
            let deadline = Instant::now() + timing.cover_budget;
            let mut wait = timing.cover_look;
            loop {
                tokio::time::sleep(wait).await;
                let Some(inner) = weak.upgrade() else {
                    return;
                };
                let library = Library(inner);
                if library.generation() != generation {
                    return;
                }
                let Some(before) = library.cover_before(&playlist, seq) else {
                    return;
                };
                library.fetch_playlist(&playlist).await;
                let artwork = library
                    .0
                    .entities
                    .playlist(&playlist)
                    .and_then(|entity| entity.artwork_url);
                let arrived = artwork.is_some() && artwork != before;
                if arrived || Instant::now() >= deadline {
                    library.cover_settled(&playlist, seq, arrived);
                    return;
                }
                wait = wait.mul_f64(1.5).min(timing.cover_look_max);
            }
        });
        task.abort_handle()
    }

    fn cover_before(&self, playlist: &str, seq: u64) -> Option<Option<String>> {
        self.edits()
            .covers
            .get(playlist)
            .filter(|job| job.seq == seq)
            .map(|job| job.before.clone())
    }

    async fn fetch_playlist(&self, playlist: &str) {
        let started_at = std::time::Instant::now();
        let path = format!("/playlists/{}", segment(playlist));
        match self.0.api.call::<Playlist>(Call::get(path)).await {
            Ok(fresh) => self.put_playlist(&fresh, started_at),
            Err(error) => tracing::debug!("[Library] cover look failed: {error}"),
        }
    }

    fn cover_settled(&self, playlist: &str, seq: u64, arrived: bool) {
        {
            let mut edits = self.edits();
            if edits.covers.get(playlist).is_none_or(|job| job.seq != seq) {
                return;
            }
            edits.covers.remove(playlist);
        }
        self.0.covers.remove(playlist);
        if !arrived {
            tracing::warn!(playlist, "[Library] the new cover did not show up in time");
        }
        self.invalidate(|key| match key {
            ListKey::Playlist { urn } => urn == playlist,
            ListKey::MyPlaylists | ListKey::UserPlaylists { .. } => true,
            _ => false,
        });
    }
}

fn problem_of(error: &ApiError) -> CoverProblem {
    match error.code().as_deref() {
        Some("artwork_too_small") => return CoverProblem::TooSmall,
        Some("artwork_too_large") => return CoverProblem::TooLarge,
        Some("artwork_unsupported") => return CoverProblem::Unsupported,
        Some("artwork_invalid") => return CoverProblem::Unreadable,
        _ => {}
    }
    if error.status() == Some(413) {
        return CoverProblem::TooLarge;
    }
    CoverProblem::NotSaved
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(status: u16, code: &str) -> ApiError {
        ApiError::Status {
            status,
            body: format!(r#"{{"code":"{code}"}}"#),
            retry_after: None,
        }
    }

    #[test]
    fn a_refused_cover_names_the_reason() {
        assert_eq!(
            problem_of(&status(422, "artwork_too_small")),
            CoverProblem::TooSmall
        );
        assert_eq!(
            problem_of(&status(415, "artwork_unsupported")),
            CoverProblem::Unsupported
        );
        assert_eq!(
            problem_of(&status(400, "artwork_invalid")),
            CoverProblem::Unreadable
        );
        assert_eq!(problem_of(&status(413, "other")), CoverProblem::TooLarge);
        assert_eq!(problem_of(&status(503, "other")), CoverProblem::NotSaved);
    }
}

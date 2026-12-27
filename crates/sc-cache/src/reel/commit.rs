use std::path::PathBuf;
use std::sync::Arc;

use tokio::io::AsyncReadExt;

use super::state::AudioReel;
use crate::audio::{MIN_AUDIO_SIZE, SNIFF_LEN, is_valid_audio};
use crate::fsops::temp_file_path;
use crate::meta::Metadata;
use crate::write::{DownloadError, commit};

impl AudioReel {
    pub(crate) async fn on_complete(&self) -> Result<PathBuf, String> {
        let mut rx = self.commit_tx.subscribe();
        loop {
            if let Some(result) = rx.borrow_and_update().clone() {
                return result;
            }
            if rx.changed().await.is_err() {
                return Err("stream ended without commit".into());
            }
        }
    }

    pub(crate) fn cancel_now(self: &Arc<Self>, err: String) {
        let should_clean = {
            let mut state = self.state();
            if state.committed || state.failed.is_some() {
                return;
            }
            state.committing = false;
            state.failed = Some(err.clone());
            state.tracking = None;
            true
        };
        if should_clean {
            self.condvar.notify_all();
            self.changed.send_replace(());
            self.poke.notify_one();
            self.commit_tx.send_replace(Some(Err(err)));
            let reel = self.clone();
            self.runtime.spawn(async move {
                tokio::fs::remove_file(&reel.part_path).await.ok();
                reel.unregister_live().await;
            });
        }
    }

    pub(crate) async fn fail(self: &Arc<Self>, err: String) {
        {
            let mut state = self.state();
            if state.committed || state.failed.is_some() {
                return;
            }
            state.committing = false;
            state.failed = Some(err.clone());
            state.tracking = None;
        }
        self.condvar.notify_all();
        self.changed.send_replace(());
        self.poke.notify_one();
        tokio::fs::remove_file(&self.part_path).await.ok();
        self.unregister_live().await;
        self.commit_tx.send_replace(Some(Err(err)));
    }

    pub(crate) async fn abort_and_cleanup(self: &Arc<Self>) {
        self.fail("aborted".into()).await;
    }

    pub(crate) async fn finish_and_commit(self: &Arc<Self>, final_len: u64) {
        let commit_now = {
            let mut state = self.state();
            if state.committed || state.committing || state.failed.is_some() {
                return;
            }
            state.complete = true;
            state.total = Some(final_len);
            state.committing = true;
            true
        };
        self.condvar.notify_all();
        self.changed.send_replace(());
        if commit_now {
            self.commit_file(final_len).await;
        }
    }

    pub(crate) async fn commit_file(self: &Arc<Self>, final_len: u64) {
        if let Err(err) = self.validate_part(final_len).await {
            self.fail(err).await;
            return;
        }
        let meta = Metadata::fresh(self.quality(), self.source);
        let copy_commit = cfg!(windows) && self.state().readers > 0;
        let committed = if copy_commit {
            let Some(parent) = self.target_path.parent() else {
                self.fail("missing target directory".into()).await;
                return;
            };
            let staged = temp_file_path(parent, &self.urn);
            if let Err(err) = tokio::fs::copy(&self.part_path, &staged).await {
                let _ = tokio::fs::remove_file(&staged).await;
                self.fail(format!("copy part for commit: {err}")).await;
                return;
            }
            match commit(&staged, &self.target_path, &meta).await {
                Ok(path) => {
                    let remove_now = {
                        let mut state = self.state();
                        if state.readers == 0 {
                            true
                        } else {
                            state.remove_part_on_close = true;
                            false
                        }
                    };
                    if remove_now {
                        tokio::fs::remove_file(&self.part_path).await.ok();
                    }
                    path
                }
                Err(DownloadError::Fatal(err) | DownloadError::Retryable(err)) => {
                    self.fail(err).await;
                    return;
                }
            }
        } else {
            match commit(&self.part_path, &self.target_path, &meta).await {
                Ok(path) => path,
                Err(DownloadError::Fatal(err) | DownloadError::Retryable(err)) => {
                    self.fail(err).await;
                    return;
                }
            }
        };
        if let Some(cache) = self.cache.upgrade() {
            cache
                .finalize_incoming(&committed, self.liked, self.expected_duration_ms)
                .await;
            cache.spawn_transcode(self.urn.clone());
        }
        {
            let mut state = self.state();
            state.committing = false;
            state.committed = true;
            state.tracking = None;
        }
        self.unregister_live().await;
        self.commit_tx.send_replace(Some(Ok(committed)));
        self.condvar.notify_all();
        self.changed.send_replace(());
    }

    async fn validate_part(&self, final_len: u64) -> Result<(), String> {
        if final_len < MIN_AUDIO_SIZE {
            return Err("Invalid audio data".into());
        }
        let mut file = tokio::fs::File::open(&self.part_path)
            .await
            .map_err(|err| format!("open part for validation: {err}"))?;
        let mut head = [0u8; SNIFF_LEN];
        let read = file
            .read(&mut head)
            .await
            .map_err(|err| format!("read part head: {err}"))?;
        if !is_valid_audio(&head[..read], final_len) {
            return Err("Invalid audio data".into());
        }
        Ok(())
    }

    async fn unregister_live(self: &Arc<Self>) {
        if let Some(cache) = self.cache.upgrade() {
            cache.remove_live_if(&self.urn, self).await;
        }
    }
}

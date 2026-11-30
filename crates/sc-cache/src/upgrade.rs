use tokio::sync::Notify;

use crate::audio::is_valid_file;
use crate::cache::Cache;
use crate::ladder::Ladder;
use crate::meta::{PlaybackQuality, read_meta};
use crate::progress::{Reporter, Tracking};
use crate::request::Request;
use crate::sync::lock;

impl Cache {
    pub(crate) async fn upgrade_cached(&self, req: &Request) -> bool {
        let urn = req.urn.as_str();
        let Some(clean) = self.resolve_clean_path(urn) else {
            return false;
        };
        let entry = self.entry_at(&clean, read_meta(&clean));
        let current = entry.quality.unwrap_or(PlaybackQuality::Sq);
        let session = self.session_token();
        let session_id = session.as_deref();
        let wanted = self.allowed_quality(req.quality, session_id);
        if current.rank() >= wanted.rank()
            || entry.accepted_short
            || self.ready_transcoder().is_none()
            || is_valid_file(&self.incoming_file_path(urn))
            || !self.claim_upgrade(urn)
        {
            return false;
        }
        let nobody_joins = Notify::new();
        let reporter = Reporter::new(self.downloads.clone(), urn);
        let tracking = Tracking::begin(reporter.clone());
        let climbed = self
            .climb(Ladder {
                target_dir: &self.roots.incoming,
                reporter: &reporter,
                urls: &req.urls,
                download_urls: &req.download_urls,
                storage_urls: &req.storage_urls,
                session_id,
                wanted,
                stored: req.storage_quality,
                above: Some(current),
                background: Some(&nobody_joins),
                bulk: false,
            })
            .await;
        drop(tracking);
        let path = match climbed {
            Ok(path) => path,
            Err(error) => {
                if self.refuses(wanted, session_id) {
                    self.release_upgrade(urn);
                }
                tracing::info!(
                    "[TrackCache] nothing above {} for {urn}: {error}",
                    current.label()
                );
                return false;
            }
        };
        let served = read_meta(&path)
            .map(|meta| meta.quality)
            .unwrap_or(PlaybackQuality::Sq);
        if served.rank() <= current.rank() {
            self.remove_incoming(urn).await;
            tracing::info!(
                "[TrackCache] upgrade for {urn} served {}, already had {}",
                served.label(),
                current.label()
            );
            return false;
        }
        self.finalize_incoming(
            &path,
            entry.pinned,
            req.expected_duration_ms.filter(|&ms| ms > 0),
        )
        .await;
        self.spawn_transcode(urn.to_string());
        tracing::info!("[TrackCache] upgrading {urn} to {}", served.label());
        true
    }

    fn claim_upgrade(&self, urn: &str) -> bool {
        lock(&self.upgrades).insert(urn.to_string())
    }

    fn release_upgrade(&self, urn: &str) {
        lock(&self.upgrades).remove(urn);
    }
}

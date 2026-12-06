use std::sync::atomic::Ordering;
use std::time::Instant;

use crate::cache::Cache;
use crate::request::{Entry, Priority};
use crate::sync::lock;
use crate::types::{BulkPhase, BulkProgress, BulkStatus, BulkView};

enum Outcome {
    Cached,
    Skipped,
    Failed,
}

impl Cache {
    pub fn bulk_cache_status(&self) -> Option<BulkStatus> {
        lock(&self.bulk_status).clone()
    }

    pub fn cancel_bulk_cache(&self) {
        self.bulk_cancel.store(true, Ordering::Relaxed);
    }

    pub fn begin_bulk_cache(&self, scope: String, total: u32) -> Result<(), String> {
        let mut slot = lock(&self.bulk_status);
        if let Some(running) = slot.as_ref() {
            return Err(format!("busy:{}", running.scope));
        }
        *slot = Some(BulkStatus {
            scope,
            total,
            done: 0,
            failed: 0,
            skipped: 0,
        });
        self.bulk_cancel.store(false, Ordering::Relaxed);
        Ok(())
    }

    pub async fn run_bulk_cache(&self, entries: Vec<Entry>) -> Option<BulkStatus> {
        let started = Instant::now();
        self.publish_bulk(BulkPhase::Start);
        let mut handles = Vec::with_capacity(entries.len());
        for entry in entries {
            if self.bulk_cancel.load(Ordering::Relaxed) {
                break;
            }
            if self.liked_has_file(&entry.urn) || self.promote_to_liked(&entry.urn).await {
                self.offline.remember_pinned(&entry.urn);
                self.record_bulk(Outcome::Skipped);
                continue;
            }
            let Ok(permit) = self.bulk_slots.clone().acquire_owned().await else {
                break;
            };
            let cache = self.clone();
            handles.push(tokio::spawn(async move {
                let _permit = permit;
                if cache.bulk_cancel.load(Ordering::Relaxed) {
                    return;
                }
                let request = cache.request_for(&entry.urn, &entry.ask, Priority::Bulk, true);
                let outcome = match cache.ensure_cached(request).await {
                    Ok(_) => {
                        cache.offline.remember_pinned(&entry.urn);
                        cache.refresh_saved();
                        Outcome::Cached
                    }
                    Err(_) => Outcome::Failed,
                };
                cache.record_bulk(outcome);
            }));
        }
        for handle in handles {
            handle.await.ok();
        }
        let cancelled = self.bulk_cancel.swap(false, Ordering::Relaxed);
        let phase = if cancelled {
            BulkPhase::Cancelled
        } else {
            BulkPhase::Done
        };
        let finished = lock(&self.bulk_status).take();
        if let Some(status) = &finished {
            let progress = BulkProgress::of(phase, status);
            self.bulk_view.set(BulkView {
                active: None,
                finished: Some(progress.clone()),
            });
            self.bulk_finished.emit(&progress);
            tracing::info!(
                "[TrackCache] bulk cache {} {} done={}/{} failed={} skipped={} in {}ms",
                status.scope,
                if cancelled { "cancelled" } else { "finished" },
                status.done,
                status.total,
                status.failed,
                status.skipped,
                started.elapsed().as_millis()
            );
        }
        finished
    }

    fn record_bulk(&self, outcome: Outcome) {
        if let Some(status) = lock(&self.bulk_status).as_mut() {
            status.done += 1;
            match outcome {
                Outcome::Cached => {}
                Outcome::Skipped => status.skipped += 1,
                Outcome::Failed => status.failed += 1,
            }
        }
        self.publish_bulk(BulkPhase::Progress);
    }

    fn publish_bulk(&self, phase: BulkPhase) {
        let Some(status) = self.bulk_cache_status() else {
            return;
        };
        let active = Some(BulkProgress::of(phase, &status));
        self.bulk_view.update(|view| view.active = active);
    }
}

#[cfg(test)]
mod tests {
    use crate::audio::MIN_AUDIO_SIZE;
    use crate::request::{Ask, Entry};
    use crate::testing::fixture;
    use crate::types::BulkPhase;

    #[tokio::test]
    async fn second_bulk_run_is_refused_until_the_first_finishes() {
        let rig = fixture("bulk-busy");
        let cache = &rig.cache;
        cache.begin_bulk_cache("playlist:1".into(), 0).unwrap();
        assert_eq!(
            cache.begin_bulk_cache("likes".into(), 3),
            Err("busy:playlist:1".to_string())
        );
        assert_eq!(cache.bulk_cache_status().unwrap().scope, "playlist:1");

        cache.run_bulk_cache(Vec::new()).await;

        assert_eq!(cache.bulk_cache_status(), None);
        assert!(cache.begin_bulk_cache("likes".into(), 3).is_ok());
    }

    #[tokio::test]
    async fn already_saved_tracks_count_as_skipped() {
        let rig = fixture("bulk-skip");
        let cache = &rig.cache;
        let urn = "soundcloud:tracks:5";
        std::fs::write(
            cache.liked_file_path(urn),
            vec![0u8; MIN_AUDIO_SIZE as usize],
        )
        .unwrap();
        cache.begin_bulk_cache("album:a".into(), 1).unwrap();
        let entry = Entry {
            urn: urn.into(),
            ask: Ask::default(),
        };
        let finished = cache.run_bulk_cache(vec![entry]).await.unwrap();
        assert_eq!(
            (finished.done, finished.skipped, finished.failed),
            (1, 1, 0)
        );
        assert_eq!(cache.bulk_cache_status(), None);
    }

    #[tokio::test]
    async fn the_bulk_slice_shows_the_run_and_keeps_its_end() {
        let rig = fixture("bulk-view");
        let cache = &rig.cache;
        let urn = "soundcloud:tracks:6";
        std::fs::write(
            cache.liked_file_path(urn),
            vec![0u8; MIN_AUDIO_SIZE as usize],
        )
        .unwrap();
        let mut events = rig._builder.store().bus().subscribe_events();
        cache.begin_bulk_cache("likes".into(), 1).unwrap();
        let entry = Entry {
            urn: urn.into(),
            ask: Ask::default(),
        };
        cache.run_bulk_cache(vec![entry]).await;
        let view = cache.bulk_view.get();
        assert!(view.active.is_none());
        let finished = view.finished.unwrap();
        assert_eq!(finished.phase, BulkPhase::Done);
        assert_eq!((finished.total, finished.done, finished.skipped), (1, 1, 1));
        let event = events.try_recv().unwrap();
        assert_eq!(event.name.as_ref(), crate::BULK_FINISHED_EVENT);
        let parsed: crate::BulkProgress = serde_json::from_value((*event.payload).clone()).unwrap();
        assert_eq!(parsed, finished);
    }
}

use std::sync::Arc;

use sc_settings::VideoKind;

use crate::source::route_url;
use crate::state::record_failure;
use crate::video::Video;

#[derive(Default)]
pub(crate) struct SideEffects {
    pub open_job: Option<(u64, String, VideoKind, String)>,
    pub touch_name: Option<String>,
    pub prefetch_url: Option<String>,
    pub trim_needed: bool,
}

impl Video {
    pub(crate) fn apply_effects(&self, effects: SideEffects) {
        if let Some(name) = effects.touch_name {
            self.0.cache.touch_cached(&name);
        }
        if let Some((seq, urn, kind, url)) = effects.open_job {
            self.spawn_open(seq, urn, kind, url);
        }
        if let Some(url) = effects.prefetch_url
            && let Err(err) = self.0.cache.load_ahead(&url)
        {
            tracing::debug!(error = %err, "[Video] prefetch skipped");
        }
        if effects.trim_needed {
            self.spawn_enforce_configured_limit();
        }
    }

    fn spawn_open(&self, seq: u64, urn: String, kind: VideoKind, url: String) {
        let weak = Arc::downgrade(&self.0);
        let cache = self.0.cache.clone();
        self.0.runtime.spawn(async move {
            let result = cache.open(&url).await;
            let Some(inner) = weak.upgrade() else {
                return;
            };
            let video = Video(inner);
            let effects = {
                let mut state = video.state();
                let current = state
                    .active
                    .as_ref()
                    .is_some_and(|active| active.open_seq == seq);
                if !current {
                    return;
                }
                match result {
                    Ok(name) => {
                        if let Some(active) = &mut state.active {
                            active.src = Some(route_url(&name));
                        }
                    }
                    Err(err) => {
                        tracing::warn!(%urn, ?kind, error = %err, "[Video] open failed");
                        record_failure(&mut state.failed, &urn, kind);
                        state.active = None;
                        state.curtain.drop_immediate();
                    }
                }
                video.reconcile_locked(&mut state, false).1
            };
            video.apply_effects(effects);
            video.wake();
        });
    }
}

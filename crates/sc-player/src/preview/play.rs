use sc_audio::{Input, PreviewRequest};
use sc_cache::Priority;
use sc_model::canonical_track_urn;
use sc_rpc::RpcError;

use super::types::{
    PlayerPreviewKind, PlayerPreviewPhase, PlayerPreviewPlay, PlayerPreviewStarted,
};
use super::{Channel, Live};
use crate::deck::{gain, settings_of};

const HOVER_FACTOR: f64 = 0.85;
const HOVER_FADE_IN_MS: u64 = 200;
const MOMENT_FADE_IN_MS: u64 = 300;
const HOVER_WINDOW_MS: u64 = 15_000;

pub(super) fn factor(kind: PlayerPreviewKind) -> f64 {
    match kind {
        PlayerPreviewKind::Hover => HOVER_FACTOR,
        PlayerPreviewKind::Moment => 1.0,
    }
}

fn refused(code: &str, why: &str) -> RpcError {
    RpcError::new(code, why)
}

fn superseded() -> RpcError {
    refused("preview_superseded", "a newer preview or a stop came first")
}

struct Pending<'a> {
    channel: &'a Channel,
    epoch: u64,
}

impl Drop for Pending<'_> {
    fn drop(&mut self) {
        let mut state = self.channel.state();
        if matches!(state.pending, Some((epoch, _)) if epoch == self.epoch) {
            state.pending = None;
            let resume = state.paused_main.is_some() && state.live.is_none();
            drop(state);
            self.channel.0.engine.preview().stop(0, self.epoch);
            if resume {
                self.channel.settle_main(self.epoch);
            }
        }
    }
}

impl Channel {
    pub(super) async fn play(
        &self,
        args: PlayerPreviewPlay,
    ) -> Result<PlayerPreviewStarted, RpcError> {
        let kind = args.kind;
        let urn =
            canonical_track_urn(&args.urn).ok_or_else(|| refused("bad_urn", "not a track urn"))?;
        let epoch = self.admit(&urn, kind)?;
        let _pending = Pending {
            channel: self,
            epoch,
        };
        let path = self.source(&urn, &args, epoch).await?;
        self.take_main(kind, epoch)?;

        let end_ms = match (args.end_ms, kind) {
            (None, PlayerPreviewKind::Hover) => Some(args.start_ms + HOVER_WINDOW_MS),
            (end, _) => end,
        };
        let fade_in = args.fade_in_ms.unwrap_or(match kind {
            PlayerPreviewKind::Hover => HOVER_FADE_IN_MS,
            PlayerPreviewKind::Moment => MOMENT_FADE_IN_MS,
        });
        let request = PreviewRequest {
            volume: self.volume(kind),
            generation: epoch,
            start_ms: args.start_ms,
            fade_in_ms: fade_in,
            crossfade_ms: args.crossfade_ms,
            end_ms,
            report: true,
        };
        let engine = self.0.engine.preview();
        let track = (kind == PlayerPreviewKind::Moment).then_some(urn.as_str());
        let started = match engine
            .play_with_volume(Input::Path(path.into()), request, track, || {
                self.volume(kind)
            })
            .await
        {
            Ok(started) => started,
            Err(error) => {
                tracing::warn!("[Preview] {urn}: {error}");
                return Err(refused("preview_failed", &error.to_string()));
            }
        };

        let mut state = self.state();
        if state.epoch != epoch {
            drop(state);
            engine.stop(0, epoch);
            return Err(superseded());
        }
        let live = Live {
            urn,
            kind,
            epoch,
            end_ms: end_ms.filter(|end| *end > started),
        };
        engine.set_volume(self.volume(kind));
        state.pinned_volume = false;
        if matches!(state.pending, Some((pending_epoch, _)) if pending_epoch == epoch) {
            state.pending = None;
        }
        state.owner = Some(kind);
        self.show_live(&live, PlayerPreviewPhase::Playing, started);
        state.live = Some(live);
        Ok(PlayerPreviewStarted { start_ms: started })
    }

    fn admit(&self, urn: &str, kind: PlayerPreviewKind) -> Result<u64, RpcError> {
        let mut state = self.state();
        if kind == PlayerPreviewKind::Hover {
            if state.owner == Some(PlayerPreviewKind::Moment)
                || matches!(state.pending, Some((_, PlayerPreviewKind::Moment)))
            {
                return Err(refused("preview_busy", "moments hold the preview channel"));
            }
            let now = self.0.player.now();
            if now.track.as_deref() == Some(urn) {
                return Err(refused("preview_busy", "this track is the playing one"));
            }
            if now.playing && !settings_of(&self.0.store).hover_preview_during_playback {
                return Err(refused("preview_busy", "a track is playing"));
            }
        }
        state.epoch += 1;
        state.pending = Some((state.epoch, kind));
        Ok(state.epoch)
    }

    async fn source(
        &self,
        urn: &str,
        args: &PlayerPreviewPlay,
        epoch: u64,
    ) -> Result<String, RpcError> {
        let cache = &self.0.cache;
        let entry = match cache.get_cache_entry(urn) {
            Some(entry) => entry,
            None if args.kind == PlayerPreviewKind::Hover && !cache.hover_preload() => {
                return Err(refused("preview_uncached", "the track is not cached"));
            }
            None => {
                let priority = match args.kind {
                    PlayerPreviewKind::Hover => Priority::Background,
                    PlayerPreviewKind::Moment => Priority::Playback,
                };
                let ensured = cache.ensure(urn, &args.ask, priority).await;
                ensured.map_err(|error| refused("preview_unavailable", &error))?
            }
        };
        if self.state().epoch != epoch {
            return Err(superseded());
        }
        if entry.accepted_short {
            return Err(refused(
                "preview_snip",
                "only a short preview of the track exists",
            ));
        }
        Ok(entry.path)
    }

    fn take_main(&self, kind: PlayerPreviewKind, epoch: u64) -> Result<(), RpcError> {
        let mut state = self.state();
        if state.epoch != epoch {
            return Err(superseded());
        }
        let player = &self.0.player;
        let now = player.now();
        let Some(urn) = now.track.filter(|_| now.playing) else {
            return Ok(());
        };
        player.pause();
        if state.paused_main.is_none() {
            state.paused_main = Some((urn, kind));
        }
        Ok(())
    }

    pub(super) fn volume(&self, kind: PlayerPreviewKind) -> f64 {
        gain(self.0.player.now().volume) * factor(kind)
    }

    pub(super) fn position(&self) -> u64 {
        self.0.engine.preview().position_ms().unwrap_or(0)
    }
}

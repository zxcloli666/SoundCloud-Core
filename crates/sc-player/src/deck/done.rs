use std::sync::Arc;

use sc_cache::{DownloadSource, PlaybackQuality as CachedQuality};
use sc_model::Track;
use sc_scrobble::{Playback, PlayedTrack};
use sc_settings::StreamQuality;

use super::Deck;
use super::job::Loaded;
use super::load::{Current, Loading, Plan};
use super::local::MISSING;
use super::notice::{NoticeKind, PlayerDeck};
use super::preload::ask_of;
use super::run::Msg;
use super::text::{clean_error, no_stream};
use crate::types::{PlaybackQuality, PlaybackSource};

impl Deck {
    pub(crate) fn on_done(&mut self, epoch: u64, result: Result<Loaded, String>) {
        let Some(loading) = self.loading.take_if(|loading| loading.epoch == epoch) else {
            return;
        };
        self.watchdog.disarm();
        match result {
            Ok(loaded) => self.on_loaded(loading, loaded),
            Err(error) => self.on_failed(loading, error),
        }
    }

    fn on_loaded(&mut self, loading: Loading, loaded: Loaded) {
        self.watchdog.reset_streak();
        let Loaded { meta, duration } = loaded;
        let plan = loading.plan;
        let file = if meta.file.urn == loading.file.urn {
            loading.file
        } else {
            meta.file
        };
        let duration = duration
            .filter(|duration| *duration > 0.0)
            .unwrap_or_else(|| f64::from(super::copy::length(&file)) / 1000.0);
        let player = self.kit.player.clone();
        player.set_duration(plan.seq, duration);
        player.set_transport(meta.quality.map(quality_of), meta.source.map(source_of));
        self.kit.cache.mark_played(&file.urn);
        player.0.playing.send_replace(Some(file.urn.clone()));
        if meta.hit && !meta.accepted_short {
            self.upgrade(&file);
        }
        if let Some(at) = loading.sought
            && let Err(error) = self.kit.engine.seek(at)
        {
            tracing::warn!("[Deck] seek to {at:.1}s after the load failed: {error}");
        }
        self.pos = self.kit.engine.position();
        self.mark_listened(false);
        self.current = Some(Current {
            epoch: loading.epoch,
            seq: plan.seq,
            track: plan.track.clone(),
            file: file.clone(),
            duration,
            accepted_short: meta.accepted_short,
            ended: false,
            received: loading.received,
            pending_seek: None,
        });
        let playing = player.read(|state| state.playing);
        if playing {
            self.kit.engine.play();
        } else {
            self.kit.engine.pause();
        }
        let sample = self.kit.engine.clock_sample();
        player.set_clock_for(
            self.pos.max(sample.pos),
            playing,
            sample.at_ms,
            plan.seq,
            self.seek_seq,
        );
        self.show(PlayerDeck {
            file: Some(file.urn.clone()),
            copy: file.urn != plan.track.urn,
            loading: false,
            duration: Some(duration),
        });
        if plan.fresh {
            self.begin_history(&plan.track);
            if let Some(scrobbler) = &self.scrobbler {
                scrobbler.track_started(
                    PlayedTrack::of(&plan.track, Some(file.as_ref())),
                    Playback {
                        position: self.pos,
                        playing,
                        duration,
                    },
                );
            }
        }
        tracing::info!(urn = %plan.track.urn, file = %file.urn, hit = meta.hit, "[Deck] loaded");
        self.schedule_preload();
    }

    fn on_failed(&mut self, loading: Loading, error: String) {
        let Loading {
            epoch, plan, file, ..
        } = loading;
        let track = plan.track.clone();
        tracing::warn!(urn = %track.urn, file = %file.urn, "[Deck] load failed: {error}");
        self.kit.engine.cancel_crossfade_prepare();
        self.kit.player.set_transport(None, None);
        self.show(PlayerDeck::default());
        let copy = file.urn != track.urn;
        if copy {
            self.kit.copies.drop_copy(&track.urn);
        }
        if !copy && no_stream(&error) {
            self.kit.copies.mark_no_stream(&track.urn);
            if !self.kit.player.has_start_gate()
                && self
                    .kit
                    .copies
                    .may_use(&track, self.settings.play_alt_uploads)
            {
                self.search_copy(epoch, plan);
                return;
            }
            self.notice(NoticeKind::NoStream, &track, None);
        } else if error == MISSING {
            if let Some(local) = &self.kit.local {
                local.missing(&track.urn);
            }
            self.notice(NoticeKind::LocalMissing, &track, None);
        } else {
            self.notice(NoticeKind::LoadError, &track, clean_error(&error));
        }
        self.give_up(&track);
    }

    fn search_copy(&mut self, epoch: u64, plan: Plan) {
        self.show(PlayerDeck {
            file: Some(plan.track.urn.clone()),
            copy: false,
            loading: true,
            duration: None,
        });
        let copies = self.kit.copies.clone();
        let player = self.kit.player.downgrade();
        let tx = self.kit.tx.clone();
        tokio::spawn(async move {
            let Some(player) = player.upgrade() else {
                return;
            };
            let found = copies.find(&player, &plan.track).await.is_some();
            let _ = tx.send(Msg::Searched { epoch, plan, found });
        });
    }

    pub(crate) fn on_searched(&mut self, epoch: u64, plan: Plan, found: bool) {
        if !self.kit.current(epoch) {
            return;
        }
        if found {
            self.begin_load(Plan { file: None, ..plan }, None);
            return;
        }
        self.show(PlayerDeck::default());
        self.notice(NoticeKind::NoStream, &plan.track, None);
        self.give_up(&plan.track);
    }

    fn give_up(&mut self, track: &Track) {
        if !self.skip_unloadable(track, false) {
            self.kit.player.room_set_playing(false);
        }
    }

    fn upgrade(&self, file: &Arc<Track>) {
        if !matches!(
            self.settings.stream_quality,
            StreamQuality::Hq | StreamQuality::Uq
        ) {
            return;
        }
        let cache = self.kit.cache.downgrade();
        let urn = file.urn.clone();
        let ask = ask_of(file);
        tokio::spawn(async move {
            if let Some(cache) = cache.upgrade()
                && cache.upgrade(&urn, &ask).await
            {
                tracing::info!(%urn, "[Deck] cached file upgraded");
            }
        });
    }
}

fn quality_of(quality: CachedQuality) -> PlaybackQuality {
    match quality {
        CachedQuality::Uq => PlaybackQuality::Uq,
        CachedQuality::Hq => PlaybackQuality::Hq,
        CachedQuality::Sq => PlaybackQuality::Sq,
    }
}

fn source_of(source: DownloadSource) -> PlaybackSource {
    match source {
        DownloadSource::Storage => PlaybackSource::Storage,
        DownloadSource::Anon => PlaybackSource::Anon,
        DownloadSource::Direct => PlaybackSource::Direct,
        DownloadSource::Api => PlaybackSource::Api,
    }
}

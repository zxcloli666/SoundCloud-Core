use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use sc_app::Store as AppStore;
use sc_model::Track;
use sc_player::{CLOCK_KEY, PREVIEW_KEY, PlayerClock};
use sc_settings::VideoKind;
use tokio::time::Instant;

use crate::curtain::{Claims, CurtainState, CurtainTiming};
use crate::fetch::FetchTiming;
use crate::pick::PickedVideo;
use crate::types::{VideoHost, VideoSync};

pub(crate) const MAX_FAILED_TRACKS: usize = 256;

#[derive(Clone, Copy, Debug)]
pub struct Timing {
    pub fetch: FetchTiming,
    pub curtain: CurtainTiming,
    pub prefetch_left: Duration,
    pub limit_cap_bytes: Option<u64>,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            fetch: FetchTiming::default(),
            curtain: CurtainTiming::default(),
            prefetch_left: Duration::from_secs(30),
            limit_cap_bytes: None,
        }
    }
}

#[derive(Clone, Default)]
pub enum WallClock {
    #[default]
    System,
    Held {
        base_ms: u64,
        origin: Instant,
    },
    Custom(Arc<dyn Fn() -> u64 + Send + Sync>),
}

impl WallClock {
    pub fn held(base_ms: u64) -> Self {
        Self::Held {
            base_ms,
            origin: Instant::now(),
        }
    }

    pub fn custom(source: impl Fn() -> u64 + Send + Sync + 'static) -> Self {
        Self::Custom(Arc::new(source))
    }

    pub(crate) fn now_ms(&self, now: Instant) -> u64 {
        match self {
            Self::System => SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |since| since.as_millis() as u64),
            Self::Held { base_ms, origin } => {
                base_ms + now.saturating_duration_since(*origin).as_millis() as u64
            }
            Self::Custom(source) => source(),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct AudioClock {
    pub pos: f64,
    pub rate: f64,
    pub playing: bool,
    pub received_at: Instant,
}

impl AudioClock {
    pub(crate) fn new(now: Instant) -> Self {
        Self {
            pos: 0.0,
            rate: 1.0,
            playing: false,
            received_at: now,
        }
    }

    pub(crate) fn position(&self, now: Instant) -> f64 {
        if self.playing {
            self.pos
                + now
                    .saturating_duration_since(self.received_at)
                    .as_secs_f64()
                    * self.rate
        } else {
            self.pos
        }
    }
}

pub(crate) struct ActiveVideo {
    pub track: String,
    pub play_seq: u64,
    pub picked: PickedVideo,
    pub open_seq: u64,
    pub src: Option<String>,
    pub src_ready: bool,
    pub base_rate: f64,
    pub duration_s: Option<f64>,
    pub nudging: bool,
}

pub(crate) struct State {
    pub clock: WallClock,
    pub audio: AudioClock,
    pub audio_jumped: bool,
    pub last_jump_pos: Option<(f64, Instant)>,
    pub visible: bool,
    pub h264: bool,
    pub reduced_motion: bool,
    pub was_still: bool,
    pub was_enabled: bool,
    pub last_limit_mb: i32,
    pub claims: Claims,
    pub last_owner: Option<String>,
    pub last_host: VideoHost,
    pub curtain: CurtainState,
    pub failed: HashMap<String, HashSet<VideoKind>>,
    pub open_seq: u64,
    pub active: Option<ActiveVideo>,
    pub anchor: VideoSync,
    pub prefetched_url: Option<String>,
}

pub(crate) fn record_failure(
    failed: &mut HashMap<String, HashSet<VideoKind>>,
    urn: &str,
    kind: VideoKind,
) {
    if failed.len() >= MAX_FAILED_TRACKS && !failed.contains_key(urn) {
        failed.clear();
    }
    failed.entry(urn.to_owned()).or_default().insert(kind);
}

pub(crate) struct MomentFeed {
    pub track: Arc<Track>,
    pub audio_s: f64,
    pub playing: bool,
}

pub(crate) fn read_moment_feed(
    store: &AppStore,
    fallback: Option<&Arc<Track>>,
    now_ms: u64,
) -> Option<MomentFeed> {
    let slice = store.get(PREVIEW_KEY)?;
    let v = &slice.value;
    if v.get("kind").and_then(|k| k.as_str()) != Some("moment") {
        return None;
    }
    let phase = v.get("phase").and_then(|p| p.as_str())?;
    let playing = match phase {
        "playing" => true,
        "paused" => false,
        _ => return None,
    };
    let urn = v.get("urn").and_then(|u| u.as_str())?;
    let pos_ms = v.get("pos").and_then(|n| n.as_u64()).unwrap_or(0);
    let at_ms = v.get("at").and_then(|n| n.as_u64()).unwrap_or(now_ms);
    let elapsed_ms = if playing {
        now_ms.saturating_sub(at_ms)
    } else {
        0
    };
    let audio_s = (pos_ms.saturating_add(elapsed_ms)) as f64 / 1000.0;
    let track = store
        .get(&format!("track:{urn}"))
        .and_then(|s| serde_json::from_value::<Track>((*s.value).clone()).ok())
        .map(Arc::new)
        .or_else(|| fallback.filter(|t| t.urn == urn).cloned())?;
    Some(MomentFeed {
        track,
        audio_s,
        playing,
    })
}

pub(crate) fn read_player_clock(store: &AppStore) -> Option<PlayerClock> {
    let slice = store.get(CLOCK_KEY)?;
    let pos = slice.value.get("pos")?.as_f64()?;
    let at = slice.value.get("at")?.as_u64()?;
    let rate = slice.value.get("rate")?.as_f64()?;
    let playing = slice.value.get("playing")?.as_bool()?;
    Some(PlayerClock {
        pos,
        at,
        rate,
        playing,
    })
}

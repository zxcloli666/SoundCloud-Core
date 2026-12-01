const PLAYS_PEAK: u32 = 8;
const SESSION_MS: u64 = 45 * 60_000;
const BREAK_MS: u64 = 15 * 60_000;

pub(crate) struct Peaks {
    track: Option<String>,
    since: Option<u64>,
    listened: u64,
    paused_at: u64,
    plays: u32,
}

impl Peaks {
    pub fn new(track: Option<String>, playing: bool, now_ms: u64) -> Self {
        Self {
            track,
            since: playing.then_some(now_ms),
            listened: 0,
            paused_at: 0,
            plays: 0,
        }
    }

    pub fn observe(&mut self, track: Option<&str>, playing: bool, now_ms: u64) -> bool {
        let mut raise = false;
        if let Some(next) = track
            && self.track.as_deref() != Some(next)
            && playing
        {
            self.plays += 1;
            raise = self.plays == PLAYS_PEAK;
        }
        self.track = track.map(str::to_string);
        if playing && self.since.is_none() {
            if self.paused_at > 0 && now_ms - self.paused_at > BREAK_MS {
                self.listened = 0;
            }
            self.since = Some(now_ms);
        } else if !playing && let Some(since) = self.since.take() {
            self.listened += now_ms - since;
            self.paused_at = now_ms;
            if self.listened >= SESSION_MS {
                self.listened = 0;
                raise = true;
            }
        }
        raise
    }
}

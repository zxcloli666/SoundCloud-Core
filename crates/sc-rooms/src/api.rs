use std::time::Duration;

use sc_api::{Api, ApiError, Call};
use sc_model::Track;
use serde::de::IgnoredAny;

use crate::clock::WallClock;
use crate::wire::{
    WireCreateBody, WireOpenPage, WireOpenRoom, WirePlaybackUpdate, WireProfile, WireReadyBody,
    WireRoomView, WireVisibilityBody,
};

const QUIET_STATUSES: &[u16] = &[403, 404, 409, 429, 503];
const QUIET_LIST_STATUSES: &[u16] = &[404, 429, 503];

#[derive(Debug, Clone)]
pub struct TimedView {
    pub view: WireRoomView,
    pub sent_at: i64,
    pub received_at: i64,
}

#[derive(Clone)]
pub struct RoomsApi {
    api: Api,
    clock: WallClock,
    poll_timeout: Duration,
    quick_timeout: Duration,
}

impl RoomsApi {
    pub fn new(
        api: Api,
        clock: WallClock,
        poll_timeout: Duration,
        quick_timeout: Duration,
    ) -> Self {
        Self {
            api,
            clock,
            poll_timeout,
            quick_timeout,
        }
    }

    async fn timed(&self, call: Call, timeout: Duration) -> Result<TimedView, ApiError> {
        let sent_at = self.clock.now_ms();
        let call = call.quiet().silent(QUIET_STATUSES).timeout(timeout);
        let view: WireRoomView = self.api.call(call).await?;
        let received_at = self.clock.now_ms();
        Ok(TimedView {
            view,
            sent_at,
            received_at,
        })
    }

    pub async fn create(
        &self,
        profile: WireProfile,
        public: bool,
        title: Option<String>,
    ) -> Result<TimedView, ApiError> {
        let body = WireCreateBody {
            name: profile.name,
            avatar_url: profile.avatar_url,
            public,
            title,
        };
        self.timed(Call::post("/rooms").json(&body), self.quick_timeout)
            .await
    }

    pub async fn join(&self, code: &str, profile: WireProfile) -> Result<TimedView, ApiError> {
        let path = format!("/rooms/{code}/members");
        self.timed(Call::post(path).json(&profile), self.quick_timeout)
            .await
    }

    pub async fn join_open(
        &self,
        host_id: &str,
        profile: WireProfile,
    ) -> Result<TimedView, ApiError> {
        let path = format!("/rooms/public/{host_id}/members");
        self.timed(Call::post(path).json(&profile), self.quick_timeout)
            .await
    }

    pub async fn peek(&self, code: &str) -> Result<TimedView, ApiError> {
        let path = format!("/rooms/{code}");
        self.timed(Call::get(path).query("follow", "true"), self.quick_timeout)
            .await
    }

    pub async fn poll(&self, code: &str, since: u64) -> Result<TimedView, ApiError> {
        let path = format!("/rooms/{code}");
        self.timed(
            Call::get(path)
                .query("since", since)
                .query("follow", "true")
                .long_poll(),
            self.poll_timeout,
        )
        .await
    }

    pub async fn playback(
        &self,
        code: &str,
        update: &WirePlaybackUpdate,
    ) -> Result<TimedView, ApiError> {
        let path = format!("/rooms/{code}/playback");
        self.timed(Call::put(path).json(update), self.quick_timeout)
            .await
    }

    pub async fn ready(&self, code: &str, track_urn: &str) -> Result<TimedView, ApiError> {
        let path = format!("/rooms/{code}/ready");
        let body = WireReadyBody {
            track_urn: track_urn.to_owned(),
        };
        self.timed(Call::put(path).json(&body), self.quick_timeout)
            .await
    }

    pub async fn visibility(&self, code: &str, public: bool) -> Result<TimedView, ApiError> {
        let path = format!("/rooms/{code}/visibility");
        let body = WireVisibilityBody { public };
        self.timed(Call::put(path).json(&body), self.quick_timeout)
            .await
    }

    pub async fn open(&self) -> Result<Vec<WireOpenRoom>, ApiError> {
        let call = Call::get("/rooms/public")
            .quiet()
            .silent(QUIET_LIST_STATUSES)
            .timeout(self.quick_timeout);
        let page: WireOpenPage = self.api.call(call).await?;
        Ok(page.collection)
    }

    pub async fn leave(&self, code: &str) -> Result<(), ApiError> {
        let path = format!("/rooms/{code}/members/me");
        let call = Call::delete(path)
            .quiet()
            .silent(QUIET_STATUSES)
            .timeout(self.quick_timeout);
        let _: IgnoredAny = self.api.call(call).await?;
        Ok(())
    }

    pub async fn fetch_track(&self, urn: &str) -> Result<Track, ApiError> {
        let encoded = encode_segment(urn);
        let path = format!("/tracks/{encoded}");
        let call = Call::get(path).quiet().timeout(self.quick_timeout);
        self.api.call(call).await
    }
}

fn encode_segment(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for byte in raw.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

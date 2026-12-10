use std::sync::Arc;

use sc_chat::api::Api;
use sc_chat::channel::Channel;
use sc_chat::store::Store;
use sc_chat::sync::SyncEngine;
use sc_chat::{
    Clock, CoreEvent, Events, HIDDEN_SYNC_EVERY_MS, Tier, Transport, TransportError,
    TransportRequest, TransportResponse, async_trait,
};

struct FixedClock;

#[async_trait]
impl Clock for FixedClock {
    fn now_ms(&self) -> i64 {
        1_000
    }

    async fn sleep(&self, _ms: u64) {}
}

struct NoTransport;

#[async_trait]
impl Transport for NoTransport {
    fn tiers(&self) -> Vec<Tier> {
        vec![Tier::Direct, Tier::Relay, Tier::Pro]
    }

    async fn exchange(
        &self,
        _request: TransportRequest,
    ) -> Result<TransportResponse, TransportError> {
        Err(TransportError::Unreachable)
    }
}

struct NoEvents;

impl Events for NoEvents {
    fn emit(&self, _event: CoreEvent) {}
}

fn engine() -> SyncEngine {
    let channel = Arc::new(Channel::new(Arc::new(FixedClock)));
    let api = Arc::new(Api::new(channel, Arc::new(NoTransport)));
    let store = Arc::new(Store::open_in_memory(&[7; 32]).unwrap());
    SyncEngine::new(api, store, Arc::new(NoEvents))
}

#[test]
fn hidden_engine_syncs_once_a_minute_without_holding() {
    let engine = engine();
    let plan = engine.plan(Tier::Relay);
    assert_eq!(plan.hold_ms, 0);
    assert_eq!(plan.delay_ms, HIDDEN_SYNC_EVERY_MS);
}

#[test]
fn visible_engine_parks_a_long_poll_at_once() {
    let engine = engine();
    assert!(engine.set_visible(true));
    assert!(!engine.set_visible(true));
    assert_eq!(engine.plan(Tier::Direct).hold_ms, 20_000);
    assert_eq!(engine.plan(Tier::Pro).hold_ms, 15_000);
    assert_eq!(engine.plan(Tier::Direct).delay_ms, 0);
}

#[test]
fn channel_follows_the_server_clock() {
    let channel = Channel::new(Arc::new(FixedClock));
    channel.note_server_now(61_000);
    assert_eq!(channel.now_ms(), 61_000);
    assert!(channel.use_ock(2));
    assert!(!channel.use_ock(9));
    assert_eq!(channel.ock_version(), 2);
}

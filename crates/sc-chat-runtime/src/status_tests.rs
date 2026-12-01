use std::sync::{Arc, Mutex};

use sc_chat::{ChatPhase, ChatStatus, CoreEvent, Events, HistoryGate, Tier, TypingEvent};
use uuid::Uuid;

use super::{StatusCell, take_engine_part};
use crate::ResetPlan;
use crate::tap::Tap;

#[derive(Default)]
struct Host(Mutex<Vec<CoreEvent>>);

impl Events for Host {
    fn emit(&self, event: CoreEvent) {
        self.0.lock().unwrap().push(event);
    }
}

fn engine_status() -> ChatStatus {
    ChatStatus {
        online: true,
        tier: Some(Tier::Relay),
        visible: true,
        history: HistoryGate {
            locked: true,
            unlocks_at: Some(9),
        },
        unread: 4,
        mentions: 1,
        requests: 2,
        ..ChatStatus::off()
    }
}

#[test]
fn the_engine_owns_delivery_and_counts_and_the_runtime_owns_the_rest() {
    let device = Uuid::new_v4();
    let mut status = ChatStatus {
        phase: ChatPhase::Ready,
        device_id: Some(device),
        send_paused: true,
        ..ChatStatus::off()
    };
    take_engine_part(&mut status, &engine_status());
    assert_eq!(status.phase, ChatPhase::Ready);
    assert_eq!(status.device_id, Some(device));
    assert!(status.send_paused);
    assert!(!status.visible);
    assert!(status.online && status.history.locked);
    assert_eq!(status.tier, Some(Tier::Relay));
    assert_eq!((status.unread, status.mentions, status.requests), (4, 1, 2));
}

#[tokio::test]
async fn engine_statuses_reach_the_host_only_through_the_runtime_status() {
    let host = Arc::new(Host::default());
    let cell = Arc::new(StatusCell::new(ResetPlan::File));
    cell.update(|status| status.chat.phase = ChatPhase::Ready);
    let mut status = cell.subscribe();
    status.mark_unchanged();
    let tap = Tap::new(
        host.clone(),
        cell.clone(),
        Arc::new(crate::SystemClock),
        tokio::runtime::Handle::current(),
    );

    tap.emit(CoreEvent::Status(engine_status()));
    assert!(status.has_changed().unwrap());
    let seen = status.borrow_and_update().clone();
    assert_eq!(seen.chat.phase, ChatPhase::Ready);
    assert_eq!(seen.chat.unread, 4);

    tap.emit(CoreEvent::Status(engine_status()));
    assert!(!status.has_changed().unwrap());

    let conversation_id = Uuid::new_v4();
    tap.emit(CoreEvent::Typing(TypingEvent {
        conversation_id,
        users: vec!["7".into()],
    }));
    let forwarded = host.0.lock().unwrap();
    assert_eq!(forwarded.len(), 1);
    assert!(
        matches!(&forwarded[0], CoreEvent::Typing(typing) if typing.conversation_id == conversation_id)
    );
}

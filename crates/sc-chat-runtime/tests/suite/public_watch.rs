use crate::support;

use sc_chat::testkit::Step;
use sc_chat::testkit::fixtures::summary;
use sc_chat::{ChatError, ConversationKind};
use support::{Kit, until};
use uuid::Uuid;

const PUBLIC: Uuid = Uuid::from_u128(0x9b);
const DIRECT: Uuid = Uuid::from_u128(0xd1);
const WATCH: &str = "/chat/public/watch";

fn seed(runtime: &sc_chat_runtime::Runtime) {
    let mut public = summary(PUBLIC, 1);
    public.kind = ConversationKind::Public;
    runtime
        .core()
        .unwrap()
        .store
        .put_conversations(&[public, summary(DIRECT, 1)])
        .unwrap();
}

fn ok() -> Step {
    Step::Empty(204, vec![])
}

#[tokio::test]
async fn an_open_public_room_is_watched_every_thirty_seconds() {
    let kit = Kit::signed_in();
    let runtime = kit.ready_watching().await;
    seed(&runtime);
    for _ in 0..3 {
        kit.server.on("POST", WATCH, ok());
    }
    kit.foreground.send_replace(true);

    runtime.set_focus(Some(PUBLIC));
    kit.clock
        .napping("the first refresh", |ms| ms == 30_000)
        .await;
    assert_eq!(kit.calls("POST", WATCH), 1);

    kit.clock.pass("the first refresh", |ms| ms == 30_000).await;
    kit.clock
        .napping("the second refresh", |ms| ms == 30_000)
        .await;
    assert_eq!(kit.calls("POST", WATCH), 2);
}

#[tokio::test]
async fn a_failed_watch_is_tried_again_after_five_seconds() {
    let kit = Kit::signed_in();
    let runtime = kit.ready_watching().await;
    seed(&runtime);
    kit.server.on("POST", WATCH, Step::Fail(ChatError::Offline));
    kit.server.on("POST", WATCH, ok());
    kit.foreground.send_replace(true);

    runtime.set_focus(Some(PUBLIC));
    kit.clock.pass("the retry", |ms| ms == 5_000).await;
    kit.clock.napping("the refresh", |ms| ms == 30_000).await;

    assert_eq!(kit.calls("POST", WATCH), 2);
}

#[tokio::test]
async fn leaving_the_public_room_stops_the_watch_once() {
    let kit = Kit::signed_in();
    let runtime = kit.ready_watching().await;
    seed(&runtime);
    kit.server.on("POST", WATCH, ok());
    kit.server.on("DELETE", WATCH, ok());
    kit.foreground.send_replace(true);
    runtime.set_focus(Some(PUBLIC));
    kit.clock.napping("the refresh", |ms| ms == 30_000).await;
    let left = kit.held.hold("DELETE", WATCH);

    runtime.set_focus(Some(DIRECT));
    left.reached().await;
    left.open();
    left.finished().await;

    kit.clock
        .quiet("no refresh is left", |ms| ms == 30_000)
        .await;
    assert_eq!(kit.calls("DELETE", WATCH), 1);
    assert_eq!(kit.calls("POST", WATCH), 1);
}

#[tokio::test]
async fn only_a_public_room_is_watched() {
    let kit = Kit::signed_in();
    let runtime = kit.ready_watching().await;
    seed(&runtime);
    kit.foreground.send_replace(true);
    let mut status = runtime.status();
    until(&mut status, "visible", |now| now.chat.visible).await;

    kit.server.on("POST", WATCH, ok());

    runtime.set_focus(Some(DIRECT));
    runtime.set_focus(None);
    runtime.set_focus(Some(Uuid::from_u128(0x404)));
    runtime.set_focus(Some(PUBLIC));
    kit.clock.napping("the refresh", |ms| ms == 30_000).await;

    assert_eq!(kit.calls("POST", WATCH), 1);
    assert_eq!(kit.calls("DELETE", WATCH), 0);
}

#[tokio::test]
async fn a_hidden_window_does_not_watch_and_showing_it_starts_the_watch() {
    let kit = Kit::signed_in();
    let runtime = kit.ready_watching().await;
    seed(&runtime);
    kit.server.on("POST", WATCH, ok());
    kit.server.on("DELETE", WATCH, ok());

    runtime.set_focus(Some(PUBLIC));
    assert_eq!(kit.calls("POST", WATCH), 0);

    kit.foreground.send_replace(true);
    kit.clock.napping("the refresh", |ms| ms == 30_000).await;
    assert_eq!(kit.calls("POST", WATCH), 1);

    let hidden = kit.held.hold("DELETE", WATCH);
    kit.foreground.send_replace(false);
    hidden.reached().await;
    hidden.open();
    kit.clock
        .quiet("no refresh is left", |ms| ms == 30_000)
        .await;
}

#[tokio::test]
async fn a_sign_out_ends_the_watch_without_telling_the_server() {
    let kit = Kit::signed_in();
    let runtime = kit.ready_watching().await;
    seed(&runtime);
    kit.server.on("POST", WATCH, ok());
    kit.foreground.send_replace(true);
    runtime.set_focus(Some(PUBLIC));
    kit.clock.napping("the refresh", |ms| ms == 30_000).await;

    kit.sign_out();

    kit.clock
        .quiet("no refresh is left", |ms| ms == 30_000)
        .await;
    assert_eq!(kit.calls("DELETE", WATCH), 0);
}

#[tokio::test]
async fn a_wipe_ends_the_watch_without_telling_the_server() {
    let kit = Kit::signed_in();
    let runtime = kit.ready_watching().await;
    seed(&runtime);
    kit.server.on("POST", WATCH, ok());
    kit.foreground.send_replace(true);
    runtime.set_focus(Some(PUBLIC));
    kit.clock.napping("the refresh", |ms| ms == 30_000).await;

    runtime.log_out().await.unwrap();

    kit.clock
        .quiet("no refresh is left", |ms| ms == 30_000)
        .await;
    assert_eq!(kit.calls("DELETE", WATCH), 0);
    assert_eq!(kit.calls("POST", WATCH), 1);
}

#[tokio::test]
async fn a_runtime_without_the_public_watch_never_calls_it() {
    let kit = Kit::signed_in();
    let runtime = kit.ready().await;
    seed(&runtime);
    kit.foreground.send_replace(true);
    let mut status = runtime.status();
    until(&mut status, "visible", |now| now.chat.visible).await;

    runtime.set_focus(Some(PUBLIC));

    kit.clock.quiet("nothing waits", |ms| ms == 30_000).await;
    assert_eq!(kit.calls("POST", WATCH), 0);
}

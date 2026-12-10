use crate::common;

use std::sync::Arc;

use bytes::Bytes;
use sc_app::Scope;
use tokio::time::{Duration, timeout};

#[tokio::test]
async fn a_stream_counts_its_listeners_and_delivers_frames() {
    let mut builder = common::builder(&Arc::default());
    let stream = builder.stream("meter.levels");
    let app = builder.build();
    let mut count = stream.listeners();

    assert!(!stream.listening());
    stream.publish(Bytes::from_static(b"lost"));

    let mut first = app.listen(Scope::Main, "meter.levels").unwrap();
    let mut second = app.listen(Scope::Main, "meter.levels").unwrap();
    assert!(stream.listening());
    assert_eq!(*count.borrow_and_update(), 2);
    assert_eq!(first.name(), "meter.levels");

    stream.publish(Bytes::from_static(b"one"));
    assert_eq!(first.next().await.unwrap(), "one");
    assert_eq!(second.next().await.unwrap(), "one");

    drop(first);
    assert!(stream.listening());
    drop(second);
    assert!(!stream.listening());
    assert_eq!(*count.borrow_and_update(), 0);
}

#[tokio::test]
async fn a_slow_listener_skips_frames_instead_of_stalling() {
    let mut builder = common::builder(&Arc::default());
    let stream = builder.stream("meter.levels");
    let app = builder.build();
    let mut listener = app.listen(Scope::Main, "meter.levels").unwrap();

    for frame in 0u8..100 {
        stream.publish(Bytes::from(vec![frame]));
    }
    let next = timeout(Duration::from_secs(1), listener.next())
        .await
        .unwrap()
        .unwrap();
    assert!(next[0] > 0);
}

#[tokio::test]
async fn only_shared_streams_reach_a_shared_scope() {
    let mut builder = common::builder(&Arc::default());
    builder.stream("meter.levels");
    builder.stream("meter.secret");
    builder.share("meter.levels");
    let app = builder.build();

    assert!(app.listen(Scope::Shared, "meter.levels").is_some());
    assert!(app.listen(Scope::Shared, "meter.secret").is_none());
    assert!(app.listen(Scope::Main, "meter.secret").is_some());
    assert!(app.listen(Scope::Main, "meter.none").is_none());
}

#[tokio::test]
#[should_panic(expected = "registered twice")]
async fn a_stream_name_is_taken_once() {
    let mut builder = common::builder(&Arc::default());
    builder.stream("meter.levels");
    builder.stream("meter.levels");
}

#[tokio::test]
#[should_panic(expected = "registered twice")]
async fn a_stream_cannot_reuse_a_slice_name() {
    let mut builder = common::builder(&Arc::default());
    builder.slice("meter.levels", 0u32);
    builder.stream("meter.levels");
}

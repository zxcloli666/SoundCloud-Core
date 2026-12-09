use std::time::Duration;

use crate::request::{Ask, Priority};
use crate::testing::{Hit, Reply, Server, fixture_with, server_bases};

const URN: &str = "soundcloud:tracks:1";

fn slow_audio(hit: &Hit) -> Reply {
    let path = hit.path.split('?').next().unwrap_or_default();
    if path.starts_with("/tracks/") {
        Reply::redirect("/audio.bin")
    } else if path == "/audio.bin" {
        Reply::audio(200 * 1024)
            .header("x-audio-quality", "hq")
            .stall_after(1024, Duration::from_millis(400))
    } else {
        Reply::json(404, "{}")
    }
}

#[tokio::test]
async fn an_ask_dropped_mid_download_does_not_strand_the_next_one() {
    let server = Server::start(slow_audio).await;
    let rig = fixture_with("chain-dropped", server_bases(&server), None);
    let cache = &rig.cache;
    let ask = || cache.request_for(URN, &Ask::default(), Priority::Playback, false);

    let dropped =
        tokio::time::timeout(Duration::from_millis(150), cache.ensure_cached(ask())).await;
    assert!(
        dropped.is_err(),
        "the first ask should still be downloading"
    );

    let next = tokio::time::timeout(Duration::from_secs(5), cache.ensure_cached(ask()))
        .await
        .expect("the next ask waited forever on the dropped download");

    assert!(next.is_ok());
    assert_eq!(server.count("/audio.bin"), 1);
}

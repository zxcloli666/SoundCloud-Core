use serde_json::Value;

use crate::send::write;
use crate::support::{Rig, TRACK_URN, entry_of, id, peer_seed, posts};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_soundcloud_link_in_the_composer_gets_its_embed() {
    let rig = Rig::with_library().await;
    rig.seed(peer_seed());
    rig.go().await;
    let conv = id(1);
    rig.deliver(2, vec![entry_of(conv, 3, posts(conv, 2..=3))])
        .await;
    rig.open(conv).await;

    write(
        &rig,
        conv,
        "listen https://soundcloud.com/loli/night-drive/s-Ab12Cd#t=1:23",
    )
    .await;
    rig.clock.pass("links settle", 350).await;
    let compose = rig
        .compose_until(conv, "the embed", |compose| {
            !compose["links"][0]["embed"].is_null()
        })
        .await;
    let embed = &compose["links"][0]["embed"];
    assert_eq!(embed["kind"], "track");
    assert_eq!(embed["urn"], TRACK_URN);
    assert_eq!(embed["title"], "Night Drive");
    assert_eq!(embed["duration_ms"], 185_000);
    assert_eq!(embed["at_ms"], 83_000);
    assert_eq!(embed["secret_token"], "s-Ab12Cd");
    assert_eq!(compose["links"][0]["urn"], TRACK_URN);

    write(
        &rig,
        conv,
        "again https://soundcloud.com/loli/night-drive/s-Ab12Cd#t=1:23",
    )
    .await;
    rig.clock.pass("links settle again", 350).await;
    let again: Value = rig
        .compose_until(conv, "the cached embed", |compose| {
            compose["text"].as_str().unwrap().starts_with("again")
                && !compose["links"][0]["embed"].is_null()
        })
        .await;
    assert_eq!(again["links"][0]["embed"]["title"], "Night Drive");
    assert_eq!(again["links"].as_array().unwrap().len(), 1);
}

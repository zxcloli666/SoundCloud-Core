mod common;

use std::time::Duration;

use sc_palette::{CoverPalette, ScenePalette};
use serde_json::{Value, json};

use crate::common::{Latch, png, rig, track};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn current_slice_uses_split_urls_avatar_fallback_and_ignores_stale_results() {
    let rig = rig().await;
    let red = [230, 30, 30];
    let amber = [230, 150, 30];
    let purple = [170, 50, 220];
    let cyan = [30, 200, 210];
    let blue = [30, 80, 230];
    let green = [30, 210, 80];

    let art1_large = "https://i1.sndcdn.com/artworks-1-large.png";
    let art1_200 = "https://i1.sndcdn.com/artworks-1-t200x200.png";
    let art1_500 = "https://i1.sndcdn.com/artworks-1-t500x500.png";
    let avatar1_large = "https://i1.sndcdn.com/avatars-1-large.png";
    let avatar1_500 = "https://i1.sndcdn.com/avatars-1-t500x500.png";

    let avatar2_large = "https://i1.sndcdn.com/avatars-2-large.png";
    let avatar2_500 = "https://i1.sndcdn.com/avatars-2-t500x500.png";

    let flat = "https://i1.sndcdn.com/flat-cover.png";

    let blue_large = "https://i1.sndcdn.com/artworks-2-large.png";
    let blue_200 = "https://i1.sndcdn.com/artworks-2-t200x200.png";
    let blue_500 = "https://i1.sndcdn.com/artworks-2-t500x500.png";
    let green_large = "https://i1.sndcdn.com/artworks-3-large.png";
    let green_200 = "https://i1.sndcdn.com/artworks-3-t200x200.png";
    let green_500 = "https://i1.sndcdn.com/artworks-3-t500x500.png";
    let broken_large = "https://i1.sndcdn.com/artworks-4-large.png";
    let broken_200 = "https://i1.sndcdn.com/artworks-4-t200x200.png";
    let broken_500 = "https://i1.sndcdn.com/artworks-4-t500x500.png";

    let blue_cover_gate = Latch::new();
    let blue_cover_done = Latch::new();
    let blue_scene_gate = Latch::new();
    let blue_scene_done = Latch::new();

    rig.images.mount(art1_200, png(red));
    rig.images.mount(art1_500, png(amber));
    rig.images.mount(avatar2_500, png(purple));
    rig.images.mount(flat, png(cyan));
    rig.images.mount_gated(
        blue_200,
        png(blue),
        blue_cover_gate.clone(),
        blue_cover_done.clone(),
    );
    rig.images.mount_gated(
        blue_500,
        png(blue),
        blue_scene_gate.clone(),
        blue_scene_done.clone(),
    );
    rig.images.mount(green_200, png(green));
    rig.images.mount(green_500, png(green));
    rig.images.mount_bad(broken_200, 200, b"corrupt".to_vec());
    rig.images.mount_bad(broken_500, 200, b"corrupt".to_vec());

    assert_eq!(rig.slice(), Value::Null);
    let mut watch = rig.palette.subscribe();

    rig.player
        .play(track(1, Some(art1_large), Some(avatar1_large)), None, None);
    rig.until("track 1 split palette", || {
        rig.slice()["coverUrl"] == art1_200 && rig.slice()["sceneUrl"] == art1_500
    })
    .await;
    let current = rig.palette.current().unwrap();
    assert_eq!(current.cover_url.as_deref(), Some(art1_200));
    assert_eq!(current.cover.as_ref().unwrap().primary, red);
    assert_eq!(current.scene_url.as_deref(), Some(art1_500));
    assert_eq!(current.scene.as_ref().unwrap().colors[1], amber);
    assert_eq!(rig.images.count(art1_200), 1);
    assert_eq!(rig.images.count(art1_500), 1);
    assert_eq!(rig.images.count(avatar1_500), 0);
    watch.changed().await.unwrap();
    assert_eq!(
        watch.borrow().as_ref().unwrap().cover_url.as_deref(),
        Some(art1_200)
    );

    rig.player
        .play(track(2, None, Some(avatar2_large)), None, None);
    rig.until("avatar fallback scene", || {
        rig.slice()["sceneUrl"] == avatar2_500
    })
    .await;
    let avatar_only = rig.palette.current().unwrap();
    assert_eq!(avatar_only.cover_url, None);
    assert_eq!(avatar_only.cover, None);
    assert_eq!(avatar_only.scene_url.as_deref(), Some(avatar2_500));
    assert_eq!(avatar_only.scene.as_ref().unwrap().colors[1], purple);
    assert_eq!(rig.images.count(avatar2_500), 1);

    rig.player.play(track(3, Some(flat), None), None, None);
    rig.until("equal url single fetch", || {
        rig.slice()["coverUrl"] == flat && rig.slice()["sceneUrl"] == flat
    })
    .await;
    let same = rig.palette.current().unwrap();
    assert_eq!(same.cover.as_ref().unwrap().primary, cyan);
    assert_eq!(same.scene.as_ref().unwrap().colors[1], cyan);
    assert_eq!(rig.images.count(flat), 1);

    rig.player
        .play(track(4, Some(blue_large), None), None, None);
    rig.images.wait_hit(blue_200).await;
    rig.images.wait_hit(blue_500).await;

    rig.player
        .play(track(5, Some(green_large), None), None, None);
    rig.until("green palette", || {
        rig.slice()["coverUrl"] == green_200 && rig.slice()["sceneUrl"] == green_500
    })
    .await;

    blue_cover_gate.open();
    blue_scene_gate.open();
    tokio::time::timeout(Duration::from_secs(5), blue_cover_done.wait())
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(5), blue_scene_done.wait())
        .await
        .unwrap();
    let blue_cover = rig.palette.cover(blue_large).await.unwrap();
    let blue_scene = rig.palette.scene(blue_500).await.unwrap();
    assert_eq!(blue_cover.primary, blue);
    assert_eq!(blue_scene.colors[1], blue);
    tokio::task::yield_now().await;
    let settled = rig.palette.current().unwrap();
    assert_eq!(settled.cover_url.as_deref(), Some(green_200));
    assert_eq!(settled.scene_url.as_deref(), Some(green_500));
    assert_eq!(settled.cover.as_ref().unwrap().primary, green);
    assert_eq!(settled.scene.as_ref().unwrap().colors[1], green);

    rig.player
        .play(track(6, Some(broken_large), None), None, None);
    rig.until("broken artwork clears slice", || rig.slice().is_null())
        .await;

    rig.player.play(track(7, None, None), None, None);
    assert!(rig.slice().is_null());

    rig.player.replace_track(track(7, Some(green_large), None));
    rig.until("replace_track populates slice", || {
        rig.slice()["coverUrl"] == green_200 && rig.slice()["sceneUrl"] == green_500
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rpc_cover_and_scene_sizes_cache_hits_and_coalesce_inflight() {
    let rig = rig().await;
    let color = [210, 60, 180];
    let cover_arg = "https://i1.sndcdn.com/artworks-99-large.png";
    let cover_target = "https://i1.sndcdn.com/artworks-99-t200x200.png";
    let gate = Latch::new();
    let done = Latch::new();
    rig.images
        .mount_gated(cover_target, png(color), gate.clone(), done.clone());

    let app_a = rig.app.clone();
    let app_b = rig.app.clone();
    let first = tokio::spawn(async move {
        app_a
            .dispatch("palette.cover", json!({ "url": cover_arg }))
            .await
            .unwrap()
    });
    let second = tokio::spawn(async move {
        app_b
            .dispatch("palette.cover", json!({ "url": cover_arg }))
            .await
            .unwrap()
    });
    rig.images.wait_hit(cover_target).await;
    gate.open();

    let (a, b) = tokio::join!(first, second);
    let a: CoverPalette = serde_json::from_value(a.unwrap()).unwrap();
    let b: CoverPalette = serde_json::from_value(b.unwrap()).unwrap();
    assert_eq!(a, b);
    assert_eq!(a.primary, color);
    assert_eq!(rig.images.count(cover_target), 1);

    let cached: CoverPalette = serde_json::from_value(
        rig.app
            .dispatch("palette.cover", json!({ "url": cover_arg }))
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(cached, a);
    assert_eq!(rig.images.count(cover_target), 1);

    let scene_exact = "https://i1.sndcdn.com/artworks-100-large.png";
    rig.images.mount(scene_exact, png(color));

    let scene_a: ScenePalette = serde_json::from_value(
        rig.app
            .dispatch("palette.scene", json!({ "url": scene_exact }))
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(scene_a.colors[1], color);
    assert_eq!(rig.images.count(scene_exact), 1);

    let scene_b: ScenePalette = serde_json::from_value(
        rig.app
            .dispatch("palette.scene", json!({ "url": scene_exact }))
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(scene_b, scene_a);
    assert_eq!(rig.images.count(scene_exact), 1);

    let missing = rig
        .app
        .dispatch(
            "palette.cover",
            json!({ "url": "https://i1.sndcdn.com/missing.png" }),
        )
        .await
        .unwrap();
    assert_eq!(missing, Value::Null);

    let blocked = rig
        .app
        .dispatch(
            "palette.cover",
            json!({ "url": "https://localhost/secret.png" }),
        )
        .await
        .unwrap();
    assert_eq!(blocked, Value::Null);
    assert_eq!(rig.images.count("https://localhost/secret.png"), 0);
}

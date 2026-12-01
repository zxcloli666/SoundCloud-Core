mod common;

use common::*;
use serde_json::json;

fn first_time(rig: &Rig) -> f64 {
    let entry = rig.entry(1);
    entry["lines"]
        .as_array()
        .unwrap()
        .iter()
        .find(|line| line["pause"] == false)
        .unwrap()["time"]
        .as_f64()
        .unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_offset_shifts_the_lines_steps_by_half_a_second_and_resets() {
    let script = Script::default().on(&lyrics_path(1), [found(SONG)]);
    let (rig, _dir) = rig(script).await;
    rig.call("lyrics.open", json!({ "urn": urn(1) })).await;
    rig.status_is(1, "synced").await;
    let rev = rig.entry(1)["rev"].clone();
    rig.call(
        "lyrics.step_offset",
        json!({ "urn": urn(1), "direction": 1 }),
    )
    .await;
    assert_eq!(rig.entry(1)["offset"], 0.5);
    assert_eq!(first_time(&rig), 10.5);
    assert_ne!(rig.entry(1)["rev"], rev);
    rig.call(
        "lyrics.step_offset",
        json!({ "urn": urn(1), "direction": -1 }),
    )
    .await;
    rig.call(
        "lyrics.step_offset",
        json!({ "urn": urn(1), "direction": -1 }),
    )
    .await;
    assert_eq!(rig.entry(1)["offset"], -0.5);
    assert_eq!(first_time(&rig), 9.5);
    rig.call("lyrics.set_offset", json!({ "urn": urn(1), "seconds": 99 }))
        .await;
    assert_eq!(rig.entry(1)["offset"], 15.0);
    rig.call("lyrics.set_offset", json!({ "urn": urn(1), "seconds": 0 }))
        .await;
    assert_eq!(rig.entry(1)["offset"], 0.0);
    assert_eq!(first_time(&rig), 10.0);
    assert_eq!(
        rig.fail(
            "lyrics.set_offset",
            json!({ "urn": urn(1), "seconds": null })
        )
        .await,
        "bad_args"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_offset_survives_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    {
        let script = Script::default().on(&lyrics_path(1), [found(SONG)]);
        let rig = open(dir.path(), script, timing()).await;
        rig.call(
            "lyrics.set_offset",
            json!({ "urn": urn(1), "seconds": 1.5 }),
        )
        .await;
        rig.lyrics.flush().await.unwrap();
    }
    let script = Script::default().on(&lyrics_path(1), [found(SONG)]);
    let rig = open(dir.path(), script, timing()).await;
    rig.call("lyrics.open", json!({ "urn": urn(1) })).await;
    rig.status_is(1, "synced").await;
    assert_eq!(rig.entry(1)["offset"], 1.5);
    assert_eq!(first_time(&rig), 11.5);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_old_offset_file_is_imported_once_in_its_order_and_capped() {
    let dir = tempfile::tempdir().unwrap();
    let mut offsets = serde_json::Map::new();
    for id in 0..505 {
        offsets.insert(format!("soundcloud:tracks:a{id:04}"), json!(1.0));
    }
    offsets.insert("soundcloud:tracks:z1".into(), json!(-2.04));
    offsets.insert("soundcloud:tracks:z2".into(), json!(40));
    offsets.insert("soundcloud:tracks:z3".into(), json!("soon"));
    write_old(
        dir.path(),
        "sc-lyrics-offset.json",
        1,
        json!({ "offsets": offsets }),
    );
    let rig = open(dir.path(), Script::default(), timing()).await;
    let at = |name: &str| rig.lyrics.offset(&format!("soundcloud:tracks:{name}"));
    assert_eq!(at("z1"), -2.0);
    assert_eq!(at("z2"), 15.0);
    assert_eq!(at("z3"), 0.0);
    let kept = (0..505)
        .filter(|id| at(&format!("a{id:04}")) == 1.0)
        .count();
    assert_eq!(kept, 500 - 2);
    assert_eq!(at("a0000"), 0.0);
    rig.lyrics.flush().await.unwrap();
    drop(rig);
    write_old(
        dir.path(),
        "sc-lyrics-offset.json",
        1,
        json!({ "offsets": { "soundcloud:tracks:z1": 9 } }),
    );
    let again = open(dir.path(), Script::default(), timing()).await;
    assert_eq!(again.lyrics.offset("soundcloud:tracks:z1"), -2.0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_unknown_old_offset_version_is_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    write_old(
        dir.path(),
        "sc-lyrics-offset.json",
        7,
        json!({ "offsets": { urn(1): 3 } }),
    );
    let rig = open(dir.path(), Script::default(), timing()).await;
    assert_eq!(rig.lyrics.offset(&urn(1)), 0.0);
}

use crate::common;

use sc_app::testing::Asked;
use sc_app::{FileFilter, OpenSpec, PickKind, SaveSpec};
use serde_json::{Value, json};

use common::rig;

const APO: &str = "Preamp: -3 dB\nFilter 1: ON PK Fc 1000 Hz Gain 4 dB Q 1.41\n";

#[tokio::test]
async fn an_eq_file_is_picked_read_and_applied() {
    let (dir, rig) = rig(false).await;
    let preset = dir.path().join("preset.txt");
    std::fs::write(&preset, APO).unwrap();
    let before = rig.slice("sound.eq");

    rig.picker.cancel();
    let cancelled = rig.call("sound.import_eq_pick", json!({})).await;
    assert_eq!(cancelled, Value::Null);
    assert_eq!(rig.slice("sound.eq"), before);

    rig.picker.answer([preset]);
    let dialog = json!({ "dialog": { "title": "Open EQ", "label": "EQ preset" } });
    let imported = rig.call("sound.import_eq_pick", dialog).await;
    assert_eq!(imported["preamp"], -3.0);
    assert_eq!(imported["used"], 1);
    let eq = rig.slice("sound.eq");
    assert_eq!(eq["enabled"], true);
    assert_eq!(eq["preamp"], -3.0);

    let open = |title: Option<&str>, label: Option<&str>| {
        Asked::Open(OpenSpec {
            kind: PickKind::File,
            title: title.map(str::to_owned),
            filter: Some(FileFilter::new(label.map(str::to_owned), &["txt", "peace"])),
            directory: None,
        })
    };
    assert_eq!(
        rig.picker.asked(),
        [open(None, None), open(Some("Open EQ"), Some("EQ preset"))]
    );
}

#[tokio::test]
async fn a_broken_or_huge_eq_file_changes_nothing() {
    let (dir, rig) = rig(false).await;
    let text = dir.path().join("notes.txt");
    let huge = dir.path().join("huge.txt");
    std::fs::write(&text, "hello").unwrap();
    std::fs::write(&huge, vec![b' '; sc_sound_app::EQ_FILE_MAX as usize + 1]).unwrap();
    let before = rig.slice("sound.eq");

    rig.picker.answer([text]);
    assert_eq!(
        rig.fail("sound.import_eq_pick", json!({})).await,
        "no_filters"
    );
    rig.picker.answer([huge]);
    assert_eq!(
        rig.fail("sound.import_eq_pick", json!({})).await,
        "too_large"
    );
    rig.picker.answer([dir.path().join("gone.txt")]);
    assert_eq!(
        rig.fail("sound.import_eq_pick", json!({})).await,
        "unreadable"
    );
    assert_eq!(rig.slice("sound.eq"), before);
}

#[tokio::test]
async fn the_eq_is_saved_where_the_user_points() {
    let (dir, rig) = rig(false).await;
    rig.call("sound.import_eq", json!({ "text": APO })).await;
    let target = dir.path().join("mine.txt");

    rig.picker.cancel();
    let cancelled = rig
        .call("sound.save_eq_pick", json!({ "format": "graphic" }))
        .await;
    assert_eq!(cancelled, json!(false));
    assert!(!target.exists());

    rig.picker.answer([target.clone()]);
    let saved = rig
        .call(
            "sound.save_eq_pick",
            json!({ "format": "apo", "dialog": { "label": "Text" } }),
        )
        .await;
    assert_eq!(saved, json!(true));
    let written = std::fs::read_to_string(&target).unwrap();
    assert_eq!(
        written,
        rig.call("sound.export_eq", json!({ "format": "apo" }))
            .await
    );
    assert!(written.contains("Preamp: -3"), "{written}");

    let save = |name: &str, label: Option<&str>| {
        Asked::Save(SaveSpec {
            title: None,
            name: name.to_owned(),
            filter: Some(FileFilter::new(label.map(str::to_owned), &["txt"])),
            directory: None,
        })
    };
    assert_eq!(
        rig.picker.asked(),
        [
            save("soundcloud-graphiceq.txt", None),
            save("soundcloud-eq.txt", Some("Text")),
        ]
    );
}

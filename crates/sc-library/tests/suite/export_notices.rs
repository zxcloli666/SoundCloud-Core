use crate::common;

use common::{Rig, Script, encoded, get, notices, page, paged, rig, settle, track_json};
use sc_api::testing::{Gate, Reply};
use sc_cache::ExportFormat;
use sc_library::{ExportStatus, LibraryNotice};
use serde_json::{Value, json};

const USER: &str = "soundcloud:users:1";

fn seed_clean(rig: &Rig, id: i64) {
    let file = rig
        .dir
        .path()
        .join("cache")
        .join("audio")
        .join(format!("soundcloud_tracks_{id}.audio"));
    std::fs::write(file, vec![b'0' + id as u8; 8192]).unwrap();
}

fn seed_incoming(rig: &Rig, id: i64) {
    let file = rig
        .dir
        .path()
        .join("cache")
        .join("audio_incoming")
        .join(format!("soundcloud_tracks_{id}.audio"));
    std::fs::write(file, vec![b'x'; 8192]).unwrap();
}

fn export_job(rig: &Rig) -> Value {
    get(&rig.app, "library.export").unwrap_or(Value::Null)
}

fn tracks_path() -> String {
    format!("/users/{}/tracks?limit=30&page=0", encoded(USER))
}

fn export_args(title: &str, format: &str) -> Value {
    json!({
        "key": { "list": "user_tracks", "urn": USER },
        "title": title,
        "format": format,
    })
}

fn parse_export_notices(
    bus: &mut tokio::sync::broadcast::Receiver<sc_app::Change>,
) -> Vec<LibraryNotice> {
    notices(bus)
        .into_iter()
        .filter_map(|v| serde_json::from_value::<LibraryNotice>(v).ok())
        .filter(|n| matches!(n, LibraryNotice::ExportFinished { .. }))
        .collect()
}

fn export_notice(change: sc_app::Change) -> Option<LibraryNotice> {
    let sc_app::Change::Event(event) = change else {
        return None;
    };
    if &*event.name != "library.notice" {
        return None;
    }
    let notice = serde_json::from_value::<LibraryNotice>(Value::clone(&event.payload)).ok()?;
    matches!(notice, LibraryNotice::ExportFinished { .. }).then_some(notice)
}

async fn wait_export_notices(
    bus: &mut tokio::sync::broadcast::Receiver<sc_app::Change>,
) -> Vec<LibraryNotice> {
    let mut found = parse_export_notices(bus);
    if !found.is_empty() {
        return found;
    }
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        let change = tokio::time::timeout_at(deadline, bus.recv())
            .await
            .expect("timed out waiting for ExportFinished notice")
            .expect("event bus closed");
        if let Some(notice) = export_notice(change) {
            found.push(notice);
            found.extend(parse_export_notices(bus));
            return found;
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn export_done_emits_typed_notice_and_reveals_first_file_via_opener() {
    let rig = rig(Script::default().on(&tracks_path(), [page([1, 2], false)])).await;
    rig.sign_in().await;
    seed_clean(&rig, 1);
    seed_clean(&rig, 2);

    let root = rig.dir.path().join("out");
    let mut bus = rig.app.store().bus().subscribe();
    rig.picker.answer([root.clone()]);
    assert_eq!(
        rig.call("library.export_pick", export_args("Night Drive", "m4a"))
            .await,
        json!(true)
    );
    settle("export done", || export_job(&rig)["status"] == "done").await;

    let job = export_job(&rig);
    assert_eq!(job["has_file"], true);
    assert!(job.get("first_path").is_none());

    let emitted = wait_export_notices(&mut bus).await;
    assert_eq!(
        emitted,
        vec![LibraryNotice::ExportFinished {
            scope: format!("user_tracks:{USER}"),
            title: "Night Drive".to_owned(),
            format: ExportFormat::M4a,
            status: ExportStatus::Done,
            total: 2,
            done: 2,
            failed: 0,
            skipped: 0,
            has_file: true,
        }]
    );

    assert_eq!(
        rig.call("library.export_reveal", Value::Null).await,
        json!(true)
    );
    let revealed = rig.opener.revealed();
    assert_eq!(revealed.len(), 1);
    assert_eq!(
        revealed[0].parent(),
        Some(root.join("Night Drive").as_path())
    );
    assert!(revealed[0].exists());

    rig.picker.answer([root]);
    assert_eq!(
        rig.call("library.export_pick", export_args("Night Drive", "m4a"))
            .await,
        json!(true)
    );
    settle("second export skipped", || {
        export_job(&rig)["status"] == "done" && export_job(&rig)["skipped"] == 2
    })
    .await;

    let second = wait_export_notices(&mut bus).await;
    assert_eq!(
        second,
        vec![LibraryNotice::ExportFinished {
            scope: format!("user_tracks:{USER}"),
            title: "Night Drive".to_owned(),
            format: ExportFormat::M4a,
            status: ExportStatus::Done,
            total: 2,
            done: 2,
            failed: 0,
            skipped: 2,
            has_file: true,
        }]
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn export_partial_reports_failed_count_and_reveals_written_file() {
    let rig = rig(Script::default().on(&tracks_path(), [page([1, 2], false)])).await;
    rig.sign_in().await;
    seed_clean(&rig, 1);
    seed_incoming(&rig, 2);

    let root = rig.dir.path().join("partial");
    let mut bus = rig.app.store().bus().subscribe();
    rig.picker.answer([root.clone()]);
    assert_eq!(
        rig.call("library.export_pick", export_args("Mix", "m4a"))
            .await,
        json!(true)
    );
    settle("partial export done", || {
        export_job(&rig)["status"] == "done"
    })
    .await;

    let emitted = wait_export_notices(&mut bus).await;
    assert_eq!(
        emitted,
        vec![LibraryNotice::ExportFinished {
            scope: format!("user_tracks:{USER}"),
            title: "Mix".to_owned(),
            format: ExportFormat::M4a,
            status: ExportStatus::Done,
            total: 2,
            done: 2,
            failed: 1,
            skipped: 0,
            has_file: true,
        }]
    );

    assert_eq!(
        rig.call("library.export_reveal", Value::Null).await,
        json!(true)
    );
    assert_eq!(
        rig.opener.revealed(),
        vec![root.join("Mix").join("01 - artist 1 - track 1.m4a")]
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn export_cancelled_emits_cancelled_notice() {
    let gate = Gate::closed();
    let rig = rig(Script::default().on(
        &tracks_path(),
        [paged(vec![track_json(1), track_json(2)], false, Value::Null).until(&gate)],
    ))
    .await;
    rig.sign_in().await;
    seed_clean(&rig, 1);
    seed_clean(&rig, 2);

    let root = rig.dir.path().join("cancel");
    let mut bus = rig.app.store().bus().subscribe();
    rig.picker.answer([root]);
    assert_eq!(
        rig.call("library.export_pick", export_args("Stopped Mix", "m4a"))
            .await,
        json!(true)
    );
    settle("export preparing", || {
        export_job(&rig)["status"] == "preparing"
    })
    .await;

    rig.call("library.export_cancel", Value::Null).await;
    assert_eq!(export_job(&rig)["cancelling"], true);
    gate.open();

    settle("export cancelled", || {
        export_job(&rig)["status"] == "cancelled"
    })
    .await;

    let emitted = wait_export_notices(&mut bus).await;
    assert_eq!(
        emitted,
        vec![LibraryNotice::ExportFinished {
            scope: format!("user_tracks:{USER}"),
            title: "Stopped Mix".to_owned(),
            format: ExportFormat::M4a,
            status: ExportStatus::Cancelled,
            total: 2,
            done: 0,
            failed: 0,
            skipped: 0,
            has_file: false,
        }]
    );
    assert_eq!(
        rig.call("library.export_reveal", Value::Null).await,
        json!(false)
    );
    assert!(rig.opener.revealed().is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn export_failed_emits_failed_notice_with_no_reveal() {
    let rig =
        rig(Script::default().on(&tracks_path(), [Reply::json(500, r#"{"error":"boom"}"#)])).await;
    rig.sign_in().await;

    let root = rig.dir.path().join("fail");
    let mut bus = rig.app.store().bus().subscribe();
    rig.picker.answer([root]);
    assert_eq!(
        rig.call("library.export_pick", export_args("Broken Mix", "m4a"))
            .await,
        json!(true)
    );
    settle("export failed", || export_job(&rig)["status"] == "failed").await;

    let emitted = wait_export_notices(&mut bus).await;
    assert_eq!(
        emitted,
        vec![LibraryNotice::ExportFinished {
            scope: format!("user_tracks:{USER}"),
            title: "Broken Mix".to_owned(),
            format: ExportFormat::M4a,
            status: ExportStatus::Failed,
            total: 0,
            done: 0,
            failed: 0,
            skipped: 0,
            has_file: false,
        }]
    );
    assert_eq!(
        rig.call("library.export_reveal", Value::Null).await,
        json!(false)
    );
    assert!(rig.opener.revealed().is_empty());
}

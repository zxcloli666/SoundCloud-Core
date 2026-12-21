use crate::common;

use std::path::{Path, PathBuf};
use std::time::Duration;

use common::{
    Rig, Script, encoded, failing, get, notices, ok, open, page, paged, rig, settle, track_json,
    urn,
};
use sc_api::testing::{Gate, Reply};
use sc_app::testing::Asked;
use sc_app::{FileFilter, OpenSpec, PickKind, SaveSpec};
use serde_json::{Value, json};

const UPLOAD: &str = "POST /tracks/upload";
const SONG_BYTES: usize = 600 * 1024;

fn song(rig: &Rig, name: &str) -> PathBuf {
    let path = rig.dir.path().join(name);
    std::fs::write(&path, "a".repeat(SONG_BYTES)).unwrap();
    path
}

fn upload(rig: &Rig, id: &str) -> Value {
    get(&rig.app, &format!("upload:{id}")).unwrap_or(Value::Null)
}

async fn choose(rig: &Rig, method: &str, path: &Path) {
    rig.picker.answer([path.to_path_buf()]);
    assert_eq!(rig.call(method, json!({})).await, json!(true));
}

async fn start(rig: &Rig, path: &Path) -> String {
    choose(rig, "library.upload_audio_pick", path).await;
    let fields = json!({ "title": " Night Drive ", "tags": ["deep house"] });
    let id = rig.call("library.upload_start", fields).await;
    id.as_str().unwrap().to_string()
}

fn draft(rig: &Rig) -> Value {
    get(&rig.app, "library.upload_draft").unwrap()
}

fn open_file(title: Option<&str>, label: Option<&str>, extensions: &[&str]) -> Asked {
    Asked::Open(OpenSpec {
        kind: PickKind::File,
        title: title.map(str::to_owned),
        filter: Some(FileFilter::new(label.map(str::to_owned), extensions)),
        directory: None,
    })
}

fn save_file(name: &str, extension: &str) -> Asked {
    Asked::Save(SaveSpec {
        title: None,
        name: name.to_owned(),
        filter: Some(FileFilter::new(None, &[extension])),
        directory: None,
    })
}

async fn phase(rig: &Rig, id: &str, phase: &str) {
    settle(phase, || upload(rig, id)["phase"] == phase).await;
}

fn seed_cached(rig: &Rig, id: i64) {
    let audio = rig.dir.path().join("cache").join("audio");
    let file = audio.join(format!("soundcloud_tracks_{id}.audio"));
    std::fs::write(file, vec![b'0' + id as u8; 8192]).unwrap();
}

fn export_job(rig: &Rig) -> Value {
    get(&rig.app, "library.export").unwrap_or(Value::Null)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_upload_reports_its_bytes_then_waits_for_processing() {
    let processed = Gate::closed();
    let rig = rig(Script::default().on(
        UPLOAD,
        [ok(r#"{"urn":"soundcloud:tracks:77"}"#).until(&processed)],
    ))
    .await;
    rig.sign_in().await;
    let path = song(&rig, "night_drive.flac");
    let cover = rig.dir.path().join("cover.png");
    std::fs::write(&cover, [137, 80, 78, 71]).unwrap();
    choose(&rig, "library.upload_artwork_pick", &cover).await;
    let id = start(&rig, &path).await;
    assert_eq!(
        draft(&rig),
        json!({ "audio": null, "artwork": null, "title": null })
    );
    assert_eq!(get(&rig.app, "library.uploads").unwrap(), json!([id]));
    phase(&rig, &id, "processing").await;
    let total = SONG_BYTES as u64;
    assert_eq!(upload(&rig, &id)["sent"], total);
    assert_eq!(upload(&rig, &id)["total"], total);
    assert_eq!(upload(&rig, &id)["title"], "Night Drive");
    processed.open();
    phase(&rig, &id, "done").await;
    assert_eq!(upload(&rig, &id)["track_urn"], "soundcloud:tracks:77");
    let hit = rig
        .server
        .hits()
        .into_iter()
        .find(|hit| hit.path == "/tracks/upload")
        .unwrap();
    assert_eq!(hit.header("x-session-id"), Some("t"));
    assert!(hit.body.contains("filename=\"night_drive.flac\""));
    assert!(hit.body.contains("filename=\"cover.png\""));
    assert!(hit.body.contains("name=\"tag_list\"\r\n\r\n\"deep house\""));
    assert!(hit.body.contains("name=\"sharing\"\r\n\r\npublic"));
    assert!(!hit.body.contains("name=\"genre\""));
    assert!(hit.body.len() > SONG_BYTES);
    rig.call("library.upload_reset", json!({ "id": id })).await;
    assert_eq!(get(&rig.app, "library.uploads").unwrap(), json!([]));
    assert_eq!(upload(&rig, &id), Value::Null);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_cancel_after_the_body_went_out_stops_waiting_for_the_answer() {
    let rig = rig(Script::default().on(
        UPLOAD,
        [Reply::json(200, "{}").after(Duration::from_secs(600))],
    ))
    .await;
    rig.sign_in().await;
    let path = song(&rig, "loop.wav");
    let id = start(&rig, &path).await;
    let second = json!({ "title": "again" });
    assert_eq!(
        failing(&rig, "library.upload_start", second.clone()).await,
        "no_audio"
    );
    choose(&rig, "library.upload_audio_pick", &path).await;
    assert_eq!(
        failing(&rig, "library.upload_start", second.clone()).await,
        "upload_running"
    );
    assert_eq!(draft(&rig)["audio"], "loop.wav");
    phase(&rig, &id, "processing").await;
    let mut bus = rig.app.store().bus().subscribe();
    rig.call("library.upload_cancel", json!({ "id": id })).await;
    settle("cancelled upload removed", || {
        upload(&rig, &id).is_null() && get(&rig.app, "library.uploads") == Some(json!([]))
    })
    .await;
    assert!(rig.library.upload(&id).is_none());
    assert!(rig.library.upload_ids().is_empty());
    assert_eq!(
        notices(&mut bus),
        vec![json!({ "kind": "upload_cancelled" })]
    );
    let next = rig.call("library.upload_start", second).await;
    assert_ne!(next.as_str(), Some(id.as_str()));
    rig.call("library.upload_cancel", json!({ "id": next }))
        .await;
    settle("second upload removed", || {
        rig.library.upload_ids().is_empty()
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_refused_upload_names_the_problem_and_a_retry_sends_it_again() {
    let refused = json!({ "code": "upload_format_unsupported", "message": "Bad format" });
    let rig = rig(Script::default().on(
        UPLOAD,
        [
            Reply::json(415, &refused.to_string()),
            ok(r#"{"urn":"soundcloud:tracks:78"}"#),
        ],
    ))
    .await;
    rig.sign_in().await;
    let missing = rig.dir.path().join("gone.mp3");
    let lost = start(&rig, &missing).await;
    phase(&rig, &lost, "failed").await;
    assert_eq!(upload(&rig, &lost)["problem"], "file_unreadable");
    assert_eq!(upload(&rig, &lost)["action"], "restart");
    let path = song(&rig, "track.mp3");
    let id = start(&rig, &path).await;
    phase(&rig, &id, "failed").await;
    let failed = upload(&rig, &id);
    assert_eq!(failed["problem"], "format");
    assert_eq!(failed["action"], "restart");
    assert_eq!(failed["reason"], "Bad format");
    assert!(failed["failed_at"].as_u64().is_some());
    let again = rig.call("library.upload_retry", json!({ "id": id })).await;
    let again = again.as_str().unwrap().to_string();
    phase(&rig, &again, "done").await;
    assert_eq!(upload(&rig, &id), Value::Null);
    assert_eq!(
        get(&rig.app, "library.uploads").unwrap(),
        json!([lost, again])
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_upload_files_are_chosen_in_rust_and_only_their_names_are_shown() {
    let rig = rig(Script::default()).await;
    let audio = song(&rig, "Night__Drive_v2.flac");
    let cover = rig.dir.path().join("art.jpg");
    std::fs::write(&cover, b"jpg").unwrap();
    let empty = json!({ "audio": null, "artwork": null, "title": null });
    assert_eq!(draft(&rig), empty);

    rig.picker.cancel();
    let dialog = json!({ "dialog": { "title": "Pick audio", "label": "Audio files" } });
    assert_eq!(
        rig.call("library.upload_audio_pick", dialog.clone()).await,
        json!(false)
    );
    rig.picker.cancel();
    assert_eq!(
        rig.call("library.upload_artwork_pick", json!({})).await,
        json!(false)
    );
    assert_eq!(draft(&rig), empty);
    assert_eq!(
        failing(&rig, "library.upload_start", json!({ "title": "x" })).await,
        "no_audio"
    );

    rig.picker.answer([audio]);
    assert_eq!(
        rig.call("library.upload_audio_pick", dialog).await,
        json!(true)
    );
    choose(&rig, "library.upload_artwork_pick", &cover).await;
    assert_eq!(
        draft(&rig),
        json!({ "audio": "Night__Drive_v2.flac", "artwork": "art.jpg", "title": "Night Drive v2" })
    );
    rig.call("library.upload_artwork_drop", Value::Null).await;
    assert_eq!(draft(&rig)["artwork"], Value::Null);
    assert_eq!(draft(&rig)["audio"], "Night__Drive_v2.flac");
    rig.call("library.upload_draft_drop", Value::Null).await;
    assert_eq!(draft(&rig), empty);

    let audio_list = sc_library::AUDIO_EXTENSIONS;
    let artwork_list = sc_library::ARTWORK_EXTENSIONS;
    assert_eq!(
        rig.picker.asked(),
        [
            open_file(Some("Pick audio"), Some("Audio files"), &audio_list),
            open_file(None, None, &artwork_list),
            open_file(Some("Pick audio"), Some("Audio files"), &audio_list),
            open_file(None, None, &artwork_list),
        ]
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_export_writes_numbered_files_once_and_skips_them_the_next_time() {
    let user = "soundcloud:users:1";
    let mut wanted = track_json(3);
    wanted["enrichment"] = json!({ "state": "done", "availability": "wanted" });
    let rig = rig(Script::default()
        .on(
            &format!("/users/{}/tracks?limit=30&page=0", encoded(user)),
            [paged(
                vec![track_json(1), wanted, track_json(2)],
                true,
                Value::Null,
            )],
        )
        .on(
            &format!("/users/{}/tracks?limit=30&page=1", encoded(user)),
            [page([1], false)],
        ))
    .await;
    rig.sign_in().await;
    seed_cached(&rig, 1);
    seed_cached(&rig, 2);
    let root = rig.dir.path().join("out");
    let export = json!({
        "key": { "list": "user_tracks", "urn": user },
        "title": "My/Mix",
        "format": "m4a",
    });
    rig.picker.cancel();
    assert_eq!(
        rig.call("library.export_pick", export.clone()).await,
        json!(false)
    );
    assert_eq!(export_job(&rig), Value::Null);
    rig.picker.answer([root.clone()]);
    assert_eq!(
        rig.call("library.export_pick", export.clone()).await,
        json!(true)
    );
    settle("export done", || export_job(&rig)["status"] == "done").await;
    let dir = root.join("My_Mix");
    let first = dir.join("01 - artist 1 - track 1.m4a");
    let job = export_job(&rig);
    assert_eq!(job["scope"], format!("user_tracks:{user}"));
    assert_eq!(job["total"], 2);
    assert_eq!(job["done"], 2);
    assert_eq!(job["failed"], 0);
    assert_eq!(job["skipped"], 0);
    assert_eq!(
        files(&dir),
        ["01 - artist 1 - track 1.m4a", "02 - artist 2 - track 2.m4a"]
    );
    assert_eq!(std::fs::read(&first).unwrap(), vec![b'1'; 8192]);
    rig.picker.answer([root.clone()]);
    assert_eq!(rig.call("library.export_pick", export).await, json!(true));
    settle("second export", || export_job(&rig)["status"] == "done").await;
    assert_eq!(export_job(&rig)["skipped"], 2);
    assert_eq!(export_job(&rig)["has_file"], true);
    assert!(export_job(&rig).get("first_path").is_none());
    assert_eq!(
        rig.call("library.export_reveal", Value::Null).await,
        json!(true)
    );
    assert_eq!(rig.opener.revealed(), vec![first]);
    let mp3 = json!({
        "key": { "list": "user_tracks", "urn": user },
        "title": "Mp3",
        "format": "mp3",
        "dialog": { "title": "Export to" },
    });
    rig.picker.answer([root]);
    rig.call("library.export_pick", mp3).await;
    settle("mp3 export", || export_job(&rig)["status"] == "done").await;
    assert_eq!(export_job(&rig)["failed"], 2);
    let folder = |title: Option<&str>| {
        Asked::Open(OpenSpec {
            kind: PickKind::Folder,
            title: title.map(str::to_owned),
            filter: None,
            directory: None,
        })
    };
    assert_eq!(
        rig.picker.asked(),
        [
            folder(None),
            folder(None),
            folder(None),
            folder(Some("Export to"))
        ]
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_single_track_saves_under_its_display_name() {
    let mut drawn = track_json(1);
    drawn["artwork_url"] = json!("https://i1.sndcdn.com/artworks-1-large.png");
    let rig = rig(Script::default().on(
        &format!("/tracks/{}", encoded(&urn(1))),
        [ok(&drawn.to_string())],
    ))
    .await;
    rig.sign_in().await;
    seed_cached(&rig, 1);
    open(&rig, json!({ "list": "track", "urn": urn(1) })).await;
    settle("track entity", || !rig.track(&urn(1)).is_null()).await;
    let dest = rig.dir.path().join("saved.m4a");
    let one = json!({ "urn": urn(1) });
    rig.picker.cancel();
    assert_eq!(
        rig.call("library.save_track_pick", one.clone()).await,
        Value::Null
    );
    assert!(!dest.exists());
    rig.picker.answer([dest.clone()]);
    let saved = rig.call("library.save_track_pick", one.clone()).await;
    assert_eq!(saved, json!(dest.to_string_lossy()));
    assert_eq!(std::fs::read(&dest).unwrap().len(), 8192);
    rig.picker.cancel();
    assert_eq!(rig.call("library.save_cover_pick", one).await, Value::Null);
    let unknown = json!({ "urn": urn(5) });
    assert_eq!(
        failing(&rig, "library.save_track_pick", unknown.clone()).await,
        "unknown_track"
    );
    assert_eq!(
        failing(&rig, "library.save_cover_pick", unknown).await,
        "unknown_track"
    );
    assert_eq!(
        rig.picker.asked(),
        [
            save_file("artist 1 - track 1.m4a", "m4a"),
            save_file("artist 1 - track 1.m4a", "m4a"),
            save_file("artist 1 - track 1.png", "png"),
        ]
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_track_without_artwork_has_no_cover_to_save() {
    let rig = rig(Script::default().on(
        &format!("/tracks/{}", encoded(&urn(2))),
        [ok(&track_json(2).to_string())],
    ))
    .await;
    rig.sign_in().await;
    open(&rig, json!({ "list": "track", "urn": urn(2) })).await;
    settle("track entity", || !rig.track(&urn(2)).is_null()).await;
    assert_eq!(
        failing(&rig, "library.save_cover_pick", json!({ "urn": urn(2) })).await,
        "no_cover"
    );
    assert!(rig.picker.asked().is_empty());
}

fn files(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

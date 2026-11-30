mod common;

use std::path::Path;
use std::time::Duration;

use common::{
    Rig, Script, encoded, failing, get, ok, open, page, paged, rig, settle, track_json, urn,
};
use sc_api::testing::{Gate, Reply};
use serde_json::{Value, json};

const UPLOAD: &str = "POST /tracks/upload";
const SONG_BYTES: usize = 600 * 1024;

fn song(rig: &Rig, name: &str) -> String {
    let path = rig.dir.path().join(name);
    std::fs::write(&path, "a".repeat(SONG_BYTES)).unwrap();
    path.to_string_lossy().into_owned()
}

fn upload(rig: &Rig, id: &str) -> Value {
    get(&rig.app, &format!("upload:{id}")).unwrap_or(Value::Null)
}

async fn start(rig: &Rig, path: &str) -> String {
    let request =
        json!({ "path": path, "fields": { "title": " Night Drive ", "tags": ["deep house"] } });
    let id = rig.call("library.upload_start", request).await;
    id.as_str().unwrap().to_string()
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
    let id = start(&rig, &path).await;
    assert_eq!(get(&rig.app, "library.uploads").unwrap(), json!([id]));
    phase(&rig, &id, "processing").await;
    let total = SONG_BYTES as u64;
    assert_eq!(upload(&rig, &id)["sent"], total);
    assert_eq!(upload(&rig, &id)["total"], total);
    assert_eq!(upload(&rig, &id)["title"], "Night Drive");
    processed.open();
    phase(&rig, &id, "done").await;
    assert_eq!(upload(&rig, &id)["trackUrn"], "soundcloud:tracks:77");
    let hit = rig
        .server
        .hits()
        .into_iter()
        .find(|hit| hit.path == "/tracks/upload")
        .unwrap();
    assert_eq!(hit.header("x-session-id"), Some("t"));
    assert!(hit.body.contains("filename=\"night_drive.flac\""));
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
    let second = json!({ "path": path, "fields": { "title": "again" } });
    assert_eq!(
        failing(&rig, "library.upload_start", second.clone()).await,
        "upload_running"
    );
    phase(&rig, &id, "processing").await;
    rig.call("library.upload_cancel", json!({ "id": id })).await;
    phase(&rig, &id, "cancelled").await;
    let next = rig.call("library.upload_start", second).await;
    assert_ne!(next.as_str(), Some(id.as_str()));
    rig.call("library.upload_cancel", json!({ "id": next }))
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
    let missing = rig
        .dir
        .path()
        .join("gone.mp3")
        .to_string_lossy()
        .into_owned();
    let lost = start(&rig, &missing).await;
    phase(&rig, &lost, "failed").await;
    assert_eq!(upload(&rig, &lost)["problem"], "fileUnreadable");
    assert_eq!(upload(&rig, &lost)["action"], "restart");
    let path = song(&rig, "track.mp3");
    let id = start(&rig, &path).await;
    phase(&rig, &id, "failed").await;
    let failed = upload(&rig, &id);
    assert_eq!(failed["problem"], "format");
    assert_eq!(failed["action"], "restart");
    assert_eq!(failed["reason"], "Bad format");
    assert!(failed["failedAt"].as_u64().is_some());
    let again = rig.call("library.upload_retry", json!({ "id": id })).await;
    let again = again.as_str().unwrap().to_string();
    phase(&rig, &again, "done").await;
    assert_eq!(upload(&rig, &id), Value::Null);
    assert_eq!(
        get(&rig.app, "library.uploads").unwrap(),
        json!([lost, again])
    );
    assert_eq!(
        rig.call(
            "library.upload_title",
            json!({ "text": "/music/Night__Drive_v2.flac" })
        )
        .await,
        "Night Drive v2"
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
        "key": { "list": "userTracks", "urn": user },
        "title": "My/Mix",
        "format": "m4a",
        "root": root.to_string_lossy(),
    });
    assert_eq!(
        rig.call("library.export", export.clone()).await,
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
    assert_eq!(rig.call("library.export", export).await, json!(true));
    settle("second export", || export_job(&rig)["status"] == "done").await;
    assert_eq!(export_job(&rig)["skipped"], 2);
    let first_path = export_job(&rig)["firstPath"].as_str().unwrap().to_string();
    assert!(first_path.ends_with(".m4a"));
    let mp3 = json!({
        "key": { "list": "userTracks", "urn": user },
        "title": "Mp3",
        "format": "mp3",
        "root": root.to_string_lossy(),
    });
    rig.call("library.export", mp3).await;
    settle("mp3 export", || export_job(&rig)["status"] == "done").await;
    assert_eq!(export_job(&rig)["failed"], 2);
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
    assert_eq!(
        rig.call("library.save_names", json!({ "urn": urn(1) }))
            .await,
        json!({ "audio": "artist 1 - track 1.m4a", "cover": "artist 1 - track 1.png", "coverExtension": "png" })
    );
    let dest = rig.dir.path().join("saved.m4a");
    let dest = dest.to_string_lossy().into_owned();
    rig.call("library.save_track", json!({ "urn": urn(1), "dest": dest }))
        .await;
    assert_eq!(std::fs::read(&dest).unwrap().len(), 8192);
    let unknown = json!({ "urn": urn(5), "dest": dest });
    assert_eq!(
        failing(&rig, "library.save_track", unknown).await,
        "unknown_track"
    );
    assert_eq!(
        rig.call("library.save_names", json!({ "urn": urn(5) }))
            .await,
        Value::Null
    );
}

fn files(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

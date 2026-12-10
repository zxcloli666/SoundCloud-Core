use crate::common;

use common::{Server, config, rig_in};
use serde_json::json;

fn write_old_files(dir: &std::path::Path) {
    let accounts = json!({
        "lastfm": { "key": "sk", "profile": { "name": "loli", "url": null, "image": null, "playcount": 9, "since": 3 } },
        "listenbrainz": null
    });
    let queue = json!({
        "lastfm": [
            { "artist": "A", "title": "T", "timestamp": 1, "duration_secs": 100, "url": null },
            { "artist": "B", "title": "U", "timestamp": 2, "duration_secs": null, "url": null }
        ]
    });
    std::fs::write(dir.join("scrobble_accounts.json"), accounts.to_string()).unwrap();
    std::fs::write(dir.join("scrobble_queue.json"), queue.to_string()).unwrap();
}

#[tokio::test]
async fn the_old_files_are_read_once_and_never_written() {
    let fm = Server::start(|_| (503, "{}".to_owned())).await;
    let lb = Server::start(|_| (503, "{}".to_owned())).await;
    let dir = tempfile::tempdir().unwrap();
    write_old_files(dir.path());
    let accounts_before = std::fs::read(dir.path().join("scrobble_accounts.json")).unwrap();
    let queue_before = std::fs::read(dir.path().join("scrobble_queue.json")).unwrap();

    {
        let rig = rig_in(dir.path(), config(&fm, &lb), |_| {});
        let status = rig.scrobbler.status();
        let profile = status.lastfm.profile.unwrap();
        assert_eq!(profile.name, "loli");
        assert_eq!(profile.playcount, Some(9));
        assert_eq!(status.lastfm.pending, 2);
        assert!(status.listenbrainz.profile.is_none());
        rig.scrobbler.flush_all().await;
        assert_eq!(rig.scrobbler.status().lastfm.pending, 2);
    }

    assert_eq!(
        std::fs::read(dir.path().join("scrobble_accounts.json")).unwrap(),
        accounts_before
    );
    assert_eq!(
        std::fs::read(dir.path().join("scrobble_queue.json")).unwrap(),
        queue_before
    );
    let saved = std::fs::read_to_string(dir.path().join("scrobble.json")).unwrap();
    assert!(saved.contains("\"durationSecs\":100"), "{saved}");
    assert!(!saved.contains("duration_secs"), "{saved}");

    std::fs::write(dir.path().join("scrobble_accounts.json"), "{}").unwrap();
    std::fs::remove_file(dir.path().join("scrobble_queue.json")).unwrap();
    let again = rig_in(dir.path(), config(&fm, &lb), |_| {});
    let status = again.scrobbler.status();
    assert_eq!(status.lastfm.profile.unwrap().name, "loli");
    assert_eq!(status.lastfm.pending, 2);
}

#[tokio::test]
async fn a_broken_old_file_leaves_a_clean_start() {
    let fm = Server::start(|_| (503, "{}".to_owned())).await;
    let lb = Server::start(|_| (503, "{}".to_owned())).await;
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("scrobble_accounts.json"), "{nope").unwrap();
    let rig = rig_in(dir.path(), config(&fm, &lb), |_| {});
    let status = rig.scrobbler.status();
    assert!(status.lastfm.profile.is_none());
    assert_eq!(status.lastfm.pending, 0);
}

#[tokio::test]
async fn the_old_flush_sends_the_imported_queue_to_last_fm() {
    let fm = Server::start(|_| (200, "{}".to_owned())).await;
    let lb = Server::start(|_| (503, "{}".to_owned())).await;
    let dir = tempfile::tempdir().unwrap();
    write_old_files(dir.path());
    let rig = rig_in(dir.path(), config(&fm, &lb), |_| {});
    rig.scrobbler.flush_all().await;
    let sent = fm.calls("track.scrobble");
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].form("artist[1]").as_deref(), Some("B"));
    assert_eq!(rig.scrobbler.status().lastfm.pending, 0);
}

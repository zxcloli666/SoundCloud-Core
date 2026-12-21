use crate::common;

use std::sync::Arc;
use std::sync::atomic::{AtomicU16, Ordering};

use common::{Seen, Server, config, rig, rig_in};
use sc_scrobble::Scrobble;
use serde_json::{Value, json};

fn track(timestamp: i64) -> Scrobble {
    Scrobble {
        artist: " Artist ".into(),
        title: "Song".into(),
        timestamp,
        duration_secs: Some(200),
        url: Some("https://soundcloud.com/a/song".into()),
    }
}

fn ok(_: &Seen) -> (u16, String) {
    (200, "{}".to_owned())
}

fn listenbrainz(seen: &Seen) -> (u16, String) {
    if seen.path.ends_with("/validate-token") {
        return (200, r#"{"valid":true,"user_name":"lb user"}"#.to_owned());
    }
    if seen.path.contains("/listen-count") {
        return (200, r#"{"payload":{"count":42}}"#.to_owned());
    }
    (200, r#"{"status":"ok"}"#.to_owned())
}

#[tokio::test]
async fn connect_listenbrainz_checks_the_token_and_reads_the_profile() {
    let fm = Server::start(ok).await;
    let lb = Server::start(listenbrainz).await;
    let rig = rig(config(&fm, &lb));
    let status = rig
        .scrobbler
        .connect_listenbrainz_token("  tkn  ")
        .await
        .unwrap();
    let profile = status.listenbrainz.profile.unwrap();
    assert_eq!(profile.name, "lb user");
    assert_eq!(profile.playcount, Some(42));
    assert_eq!(profile.url.unwrap(), format!("{}/user/lb%20user/", lb.base));
    let validate = &lb.calls("validate-token")[0];
    assert!(validate.headers.contains("authorization: token tkn"));
    assert!(lb.calls("/user/lb%20user/listen-count").len() == 1);
}

#[tokio::test]
async fn a_bad_listenbrainz_token_is_invalid() {
    let fm = Server::start(ok).await;
    let lb = Server::start(|_| (200, r#"{"valid":false}"#.to_owned())).await;
    let rig = rig(config(&fm, &lb));
    assert_eq!(
        rig.scrobbler
            .connect_listenbrainz_token("x")
            .await
            .unwrap_err(),
        "invalid"
    );
    assert_eq!(
        rig.scrobbler
            .connect_listenbrainz_token("   ")
            .await
            .unwrap_err(),
        "invalid"
    );
    assert!(rig.scrobbler.status().listenbrainz.profile.is_none());
}

#[tokio::test]
async fn a_scrobble_goes_to_every_connected_service() {
    let fm = Server::start(|seen| match seen.form("method").as_deref() {
        Some("auth.getToken") => (200, r#"{"token":"t"}"#.to_owned()),
        Some("auth.getSession") => (200, r#"{"session":{"name":"loli","key":"sk"}}"#.to_owned()),
        _ => (200, "{}".to_owned()),
    })
    .await;
    let lb = Server::start(listenbrainz).await;
    let rig = rig(config(&fm, &lb));
    rig.scrobbler
        .connect_listenbrainz_token("tkn")
        .await
        .unwrap();
    rig.scrobbler.lastfm_auth_start().await.unwrap();
    assert!(rig.scrobbler.lastfm_auth_check().await.unwrap());

    rig.scrobbler.enqueue(track(1_700_000_000)).await;

    let sent = fm.calls("track.scrobble");
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].form("artist[0]").as_deref(), Some("Artist"));
    assert_eq!(sent[0].form("timestamp[0]").as_deref(), Some("1700000000"));
    assert_eq!(sent[0].form("sk").as_deref(), Some("sk"));
    assert!(sent[0].form("api_sig").is_some());
    let listens = lb.calls("submit-listens");
    assert_eq!(listens.len(), 1);
    let body: Value = serde_json::from_str(&listens[0].body).unwrap();
    assert_eq!(body["listen_type"], "single");
    assert_eq!(body["payload"][0]["listened_at"], 1_700_000_000);
    let status = rig.scrobbler.status();
    assert_eq!(status.lastfm.pending, 0);
    assert_eq!(status.listenbrainz.pending, 0);
}

#[tokio::test]
async fn tracks_wait_in_the_queue_while_the_service_is_down() {
    let fm = Server::start(ok).await;
    let down = Arc::new(AtomicU16::new(503));
    let state = down.clone();
    let lb = Server::start(move |seen| {
        if seen.path.ends_with("/validate-token") {
            return (200, r#"{"valid":true,"user_name":"u"}"#.to_owned());
        }
        (
            state.load(Ordering::SeqCst),
            r#"{"status":"ok"}"#.to_owned(),
        )
    })
    .await;
    let rig = rig(config(&fm, &lb));
    rig.scrobbler
        .connect_listenbrainz_token("tkn")
        .await
        .unwrap();
    for at in 0..3 {
        rig.scrobbler.enqueue(track(at)).await;
    }
    let status = rig.scrobbler.status();
    assert_eq!(status.listenbrainz.pending, 3);
    let error = status.last_error.unwrap();
    assert_eq!(serde_json::to_value(&error).unwrap()["kind"], "retry");

    down.store(200, Ordering::SeqCst);
    rig.scrobbler.flush_all().await;
    let status = rig.scrobbler.status();
    assert_eq!(status.listenbrainz.pending, 0);
    assert!(status.last_error.is_none());
    let last = lb.calls("submit-listens").pop().unwrap();
    let body: Value = serde_json::from_str(&last.body).unwrap();
    assert_eq!(body["listen_type"], "import");
    assert_eq!(body["payload"].as_array().unwrap().len(), 3);
}

#[tokio::test]
async fn an_expired_session_drops_the_account_and_keeps_the_queue() {
    let fm = Server::start(ok).await;
    let lb = Server::start(|seen| {
        if seen.path.ends_with("/validate-token") {
            (200, r#"{"valid":true,"user_name":"u"}"#.to_owned())
        } else if seen.path.contains("/listen-count") {
            (200, "{}".to_owned())
        } else {
            (401, "{}".to_owned())
        }
    })
    .await;
    let rig = rig(config(&fm, &lb));
    rig.scrobbler
        .connect_listenbrainz_token("tkn")
        .await
        .unwrap();
    rig.scrobbler.enqueue(track(1)).await;
    let status = rig.scrobbler.status();
    assert!(status.listenbrainz.profile.is_none());
    assert_eq!(status.listenbrainz.pending, 1);
    assert_eq!(
        serde_json::to_value(status.last_error.unwrap()).unwrap()["kind"],
        "session"
    );
}

#[tokio::test]
async fn a_rejected_batch_is_dropped_so_it_cannot_block_the_rest() {
    let fm = Server::start(ok).await;
    let lb = Server::start(|seen| {
        if seen.path.ends_with("/validate-token") {
            (200, r#"{"valid":true,"user_name":"u"}"#.to_owned())
        } else if seen.path.contains("/listen-count") {
            (200, "{}".to_owned())
        } else {
            (400, r#"{"error":"bad"}"#.to_owned())
        }
    })
    .await;
    let rig = rig(config(&fm, &lb));
    rig.scrobbler
        .connect_listenbrainz_token("tkn")
        .await
        .unwrap();
    rig.scrobbler.enqueue(track(1)).await;
    let status = rig.scrobbler.status();
    assert_eq!(status.listenbrainz.pending, 0);
    assert_eq!(
        serde_json::to_value(status.last_error.unwrap()).unwrap()["kind"],
        "rejected"
    );
}

#[tokio::test]
async fn disconnect_forgets_the_account_and_its_queue() {
    let fm = Server::start(ok).await;
    let lb = Server::start(|seen| {
        if seen.path.ends_with("/validate-token") {
            (200, r#"{"valid":true,"user_name":"u"}"#.to_owned())
        } else {
            (503, "{}".to_owned())
        }
    })
    .await;
    let rig = rig(config(&fm, &lb));
    rig.scrobbler
        .connect_listenbrainz_token("tkn")
        .await
        .unwrap();
    rig.scrobbler.enqueue(track(1)).await;
    assert_eq!(rig.scrobbler.status().listenbrainz.pending, 1);
    let status = rig
        .scrobbler
        .disconnect(sc_scrobble::Service::Listenbrainz)
        .await;
    assert!(status.listenbrainz.profile.is_none());
    assert_eq!(status.listenbrainz.pending, 0);
    assert!(status.last_error.is_none());
}

#[tokio::test]
async fn accounts_and_queue_survive_a_restart() {
    let fm = Server::start(ok).await;
    let lb = Server::start(|seen| {
        if seen.path.ends_with("/validate-token") {
            (200, r#"{"valid":true,"user_name":"u"}"#.to_owned())
        } else {
            (503, "{}".to_owned())
        }
    })
    .await;
    let dir = tempfile::tempdir().unwrap();
    {
        let rig = rig_in(dir.path(), config(&fm, &lb), |_| {});
        rig.scrobbler
            .connect_listenbrainz_token("tkn")
            .await
            .unwrap();
        rig.scrobbler.enqueue(track(7)).await;
    }
    let again = rig_in(dir.path(), config(&fm, &lb), |_| {});
    let status = again.scrobbler.status();
    assert_eq!(status.listenbrainz.profile.unwrap().name, "u");
    assert_eq!(status.listenbrainz.pending, 1);
}

#[tokio::test]
async fn the_methods_are_registered_and_typed() {
    let fm = Server::start(ok).await;
    let lb = Server::start(listenbrainz).await;
    let rig = rig(config(&fm, &lb));
    let methods = [
        "scrobble.status",
        "scrobble.refresh",
        "scrobble.disconnect",
        "scrobble.now_playing",
        "scrobble.submit",
        "scrobble.lastfm_auth_start",
        "scrobble.lastfm_auth_finish",
        "scrobble.lastfm_auth_cancel",
        "scrobble.listenbrainz_connect",
    ];
    for method in methods {
        assert!(rig.app.has_method(method), "missing {method}");
    }
    let ts = rig.app.typescript();
    assert!(ts.contains("\"scrobble.state\": ScrobbleStatus;"), "{ts}");
    assert!(ts.contains("\"scrobble.live\": LiveScrobble;"), "{ts}");
    assert!(ts.contains("export type LastfmAuth"), "{ts}");

    let connected = rig
        .app
        .dispatch("scrobble.listenbrainz_connect", json!({ "token": "tkn" }))
        .await
        .unwrap();
    assert_eq!(connected["listenbrainz"]["profile"]["name"], "lb user");
    let snapshot = rig.app.snapshot(&["scrobble.state".to_owned()]);
    assert_eq!(
        snapshot.slices[0].value["listenbrainz"]["profile"]["name"],
        "lb user"
    );
    let state = &snapshot.slices[0].value;
    assert!(state.get("lastfm_auth").is_some() && state.get("last_error").is_some());
    assert!(state.get("lastfmAuth").is_none());
    assert_eq!(
        serde_json::to_value(track(1)).unwrap()["duration_secs"],
        200
    );
    assert!(ts.contains("duration_secs"), "{ts}");
    rig.app
        .dispatch("scrobble.submit", json!({ "track": track(5) }))
        .await
        .unwrap();
    assert_eq!(lb.calls("submit-listens").len(), 1);
    let error = rig
        .app
        .dispatch("scrobble.listenbrainz_connect", json!({ "token": " " }))
        .await
        .unwrap_err();
    assert_eq!(error.message, "invalid");
}

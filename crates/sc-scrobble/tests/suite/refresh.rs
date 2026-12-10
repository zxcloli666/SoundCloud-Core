use crate::common;

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use common::{Seen, Server, config, rig};
use serde_json::Value;

#[tokio::test]
async fn scrobble_refresh_updates_connected_profiles_and_slice() {
    let lfm_plays = Arc::new(AtomicU64::new(100));
    let lb_plays = Arc::new(AtomicU64::new(42));
    let lfm_ref = lfm_plays.clone();
    let lb_ref = lb_plays.clone();

    let fm = Server::start(move |seen: &Seen| match seen.form("method").as_deref() {
        Some("auth.getToken") => (200, r#"{"token":"tok"}"#.to_owned()),
        Some("auth.getSession") => (200, r#"{"session":{"name":"loli","key":"sk"}}"#.to_owned()),
        Some("user.getInfo") => {
            let count = lfm_ref.load(Ordering::SeqCst);
            (
                200,
                format!(
                    r#"{{"user":{{"name":"loli","playcount":"{count}","url":"https://last.fm/user/loli","image":[]}}}}"#
                ),
            )
        }
        _ => (200, "{}".to_owned()),
    })
    .await;

    let lb = Server::start(move |seen: &Seen| {
        if seen.path.ends_with("/validate-token") {
            return (200, r#"{"valid":true,"user_name":"lb user"}"#.to_owned());
        }
        if seen.path.contains("/listen-count") {
            let count = lb_ref.load(Ordering::SeqCst);
            return (200, format!(r#"{{"payload":{{"count":{count}}}}}"#));
        }
        (200, r#"{"status":"ok"}"#.to_owned())
    })
    .await;

    let rig = rig(config(&fm, &lb));
    rig.scrobbler
        .connect_listenbrainz_token("tkn")
        .await
        .unwrap();
    rig.scrobbler.lastfm_auth_start().await.unwrap();
    assert!(rig.scrobbler.lastfm_auth_check().await.unwrap());

    let before = rig.scrobbler.status();
    assert_eq!(before.lastfm.profile.as_ref().unwrap().playcount, Some(100));
    assert_eq!(
        before.listenbrainz.profile.as_ref().unwrap().playcount,
        Some(42)
    );

    lfm_plays.store(155, Ordering::SeqCst);
    lb_plays.store(89, Ordering::SeqCst);

    let refreshed = rig
        .app
        .dispatch("scrobble.refresh", Value::Null)
        .await
        .unwrap();
    assert_eq!(refreshed["lastfm"]["profile"]["playcount"], 155);
    assert_eq!(refreshed["listenbrainz"]["profile"]["playcount"], 89);

    let snap = rig.app.snapshot(&["scrobble.state".to_owned()]);
    let state = &snap.slices[0].value;
    assert_eq!(state["lastfm"]["profile"]["playcount"], 155);
    assert_eq!(state["listenbrainz"]["profile"]["playcount"], 89);
    assert!(fm.calls("user.getInfo").len() >= 2);
    assert!(lb.calls("/user/lb%20user/listen-count").len() >= 2);
}

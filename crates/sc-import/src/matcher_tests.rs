use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use sc_api::testing::{Reply, Server, endpoints, net};
use sc_api::{Api, Session};

use crate::config::Timing;
use crate::matcher::match_chunk;
use crate::matcher_finder::finder_query;
use crate::source::ExtTrack;

#[tokio::test]
async fn retries_a_503_and_keeps_the_order_of_results() {
    let dir = tempfile::tempdir().unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let seen = calls.clone();
    let server = Server::start(move |hit| {
        if hit.path == "/tracks/match" {
            let n = seen.fetch_add(1, Ordering::SeqCst);
            if n == 0 {
                return Reply::json(503, "{}").header("retry-after", "0");
            }
            return Reply::json(
                200,
                r#"{"results":[{"urn":"soundcloud:tracks:7"},{"urn":null}]}"#,
            );
        }
        Reply::json(200, "{}")
    })
    .await;
    let closed = Server::closed().await;
    let api = Api::new(net(dir.path()), endpoints(&server.base, &closed, &closed));
    api.set_session(Some(Session {
        token: "session".into(),
        premium: false,
    }));
    let chunk = vec![
        ExtTrack {
            artist: "A".into(),
            title: "One".into(),
            duration_ms: Some(1000),
        },
        ExtTrack {
            artist: "B".into(),
            title: "Two".into(),
            duration_ms: None,
        },
    ];
    let timing = Timing {
        match_retry_pause: Duration::ZERO,
        ..Timing::default()
    };
    let cancel = AtomicBool::new(false);

    let urns = match_chunk(&api, &timing, &chunk, &cancel).await.unwrap();

    assert_eq!(urns, vec![Some("soundcloud:tracks:7".to_string()), None]);
    let match_hits: Vec<_> = server
        .hits()
        .into_iter()
        .filter(|hit| hit.path == "/tracks/match")
        .collect();
    assert_eq!(match_hits.len(), 2);
    assert_eq!(match_hits[1].header("x-session-id"), Some("session"));
    assert_eq!(
        match_hits[1].body,
        r#"{"items":[{"artist":"A","title":"One","duration_ms":1000},{"artist":"B","title":"Two","duration_ms":null}]}"#
    );
}

#[test]
fn finder_query_simplifies_artist_and_brackets() {
    assert_eq!(
        finder_query("Skrillex, Sirah", "Bangarang (feat. Sirah) [Official]"),
        "Skrillex Bangarang"
    );
    assert_eq!(
        finder_query("Daft Punk feat. Pharrell", "(Only)"),
        "Daft Punk (Only)"
    );
}

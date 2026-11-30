use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::fake_relay::{self, FakeRelay, Kind, Reply};
use crate::attempt::AttemptRing;
use crate::audio_route;
use crate::dns;
use crate::edge::{self, Edge, Hop, Tier};
use crate::fetch::{self, FetchRequest, FetchResponse, Head};
use crate::pace::PaceTracker;
use crate::relay_speed::RelaySpeed;
use crate::trace::TraceState;
use crate::traced::Tracer;

const ME: &str = "https://api.scnative.dev/me";

struct Rig {
    node: FakeRelay,
    edge: Edge,
    attempts: AttemptRing,
    tracer: Tracer,
    client: wreq::Client,
}

async fn rig() -> Rig {
    let edge = Edge::default();
    let attempts = AttemptRing::new();
    let tracer = Tracer::new(
        edge.clone(),
        attempts.clone(),
        TraceState::new(),
        "test".to_string(),
    );
    Rig {
        node: fake_relay::serve(Kind::Staging).await,
        edge,
        attempts,
        tracer,
        client: wreq::Client::builder().no_proxy().build().unwrap(),
    }
}

impl Rig {
    fn pro_hop(&self) -> Hop {
        Hop {
            url: edge::through_pro(&self.node.route(), ME),
            tier: Tier::Pro,
            origin: "api".to_string(),
        }
    }

    async fn fetched(&self, hops: Vec<Hop>) -> FetchResponse {
        let pro = self.node.pro(self.edge.clone());
        let dns = dns::build(self.edge.clone(), None, None, Vec::new());
        let request = FetchRequest {
            id: 1,
            url: ME.to_string(),
            method: "GET".to_string(),
            headers: Vec::new(),
            body: None,
            timeout_ms: Some(20_000),
            route: None,
            long_poll: false,
            trace: None,
        };
        let client = &self.client;
        fetch::perform_routed(
            client,
            client,
            client,
            &pro,
            &self.edge,
            &self.tracer,
            &dns,
            &PaceTracker::new(),
            hops,
            request,
        )
        .await
    }
}

async fn relay_answering(body: &'static str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let mut head = [0u8; 2048];
            let _ = socket.read(&mut head).await;
            let reply = format!(
                "HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = socket.write_all(reply.as_bytes()).await;
        }
    });
    format!("http://{addr}/me")
}

#[tokio::test(flavor = "multi_thread")]
async fn a_fetch_reaches_the_pro_tier_in_process_with_its_trace() {
    let rig = rig().await;
    let headers = vec![("content-type".to_string(), "application/json".to_string())];
    rig.node.reply(Reply {
        status: 200,
        headers,
        body: b"{}".to_vec(),
    });

    let answer = rig.fetched(vec![rig.pro_hop()]).await;

    assert!(
        matches!(answer.head, Head::Answer { status: 200, .. }),
        "{:?}",
        answer.head
    );
    assert_eq!(answer.body, b"{}");
    let seen = &rig.node.seen()[0];
    assert_eq!(seen.url, ME);
    assert!(seen.header("traceparent").is_some());
    assert_eq!(seen.header("x-scd-version"), Some("test"));
    let attempt = &rig.attempts.newest_first(1)[0];
    assert_eq!((attempt.hop.as_str(), attempt.tier), ("p1", Tier::Pro));
    assert_eq!((attempt.path.as_str(), attempt.status), ("/me", 200));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_pro_node_falls_over_to_the_next_hop() {
    let rig = rig().await;
    rig.node.fail_opens(1);
    let relay = Hop {
        url: relay_answering("relayed").await,
        tier: Tier::Relay,
        origin: "api".to_string(),
    };

    let answer = rig.fetched(vec![rig.pro_hop(), relay]).await;

    assert!(
        matches!(answer.head, Head::Answer { status: 200, .. }),
        "{:?}",
        answer.head
    );
    assert_eq!(answer.body, b"relayed");
    let tried: Vec<(Tier, u16)> = rig
        .attempts
        .oldest_first()
        .iter()
        .map(|attempt| (attempt.tier, attempt.status))
        .collect();
    assert_eq!(tried, [(Tier::Pro, 502), (Tier::Relay, 200)]);
}

#[tokio::test(flavor = "multi_thread")]
async fn audio_streams_through_the_pro_tier_with_the_session() {
    let rig = rig().await;
    rig.node.reply(Reply {
        status: 200,
        headers: Vec::new(),
        body: b"audio".to_vec(),
    });
    let pro = rig.node.pro(rig.edge.clone());
    let speed = RelaySpeed::new(rig.edge.clone(), None);
    let hops = [rig.pro_hop()];

    let (answer, at) = audio_route::first_answer(
        &rig.client,
        &pro,
        &rig.edge,
        &rig.tracer,
        &speed,
        &hops,
        Some("s1"),
    )
    .await
    .unwrap();

    assert_eq!(at, 0);
    assert_eq!(answer.text().await.unwrap(), "audio");
    assert_eq!(rig.node.seen()[0].header("x-session-id"), Some("s1"));
}

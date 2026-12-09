use std::fs;
use std::path::Path;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use sc_net::{Edge, Tier};
use serde_json::{Value, json};
use tokio::sync::broadcast;

#[test]
fn edge_pins_persist_to_edge_state_json_and_reload_across_restart() {
    let dir = tempfile::tempdir().unwrap();
    let state_path = dir.path().join("edge_state.json");

    let (tx, _) = broadcast::channel(32);
    let edge = Edge::new(Some(dir.path().to_path_buf()), tx);
    edge.escalate_relayed("test");
    edge.edge_note("images", Tier::Relay, true);

    let saved = wait_json(&state_path, |doc| {
        doc["pins"].get("images").is_some()
            && doc["pins"].get("stream").is_some()
            && doc["pro"]
                .as_array()
                .is_some_and(|list| list.iter().any(|item| item == "stream"))
    });
    assert!(
        !saved["pro"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item == "images")
    );

    let (tx2, _) = broadcast::channel(32);
    let restarted = Edge::new(Some(dir.path().to_path_buf()), tx2);
    let pins = restarted.pins();
    assert!(pins.iter().any(|(label, _)| label == "images"));
    assert!(pins.iter().any(|(label, _)| label == "stream"));
    let pro = restarted.pro_pins();
    assert!(pro.iter().any(|label| label == "stream"));
    assert!(!pro.iter().any(|label| label == "images"));

    let image_plan = restarted.plan("https://images.scnative.dev/cover.jpg");
    assert_eq!(image_plan.first().map(|hop| hop.tier), Some(Tier::Relay));
    let stream_plan = restarted.audio_plan("https://stream.scnative.dev/audio");
    assert_eq!(stream_plan.first().map(|hop| hop.tier), Some(Tier::Pro));
}

#[test]
fn expired_edge_state_json_entries_on_disk_are_ignored_on_load() {
    let dir = tempfile::tempdir().unwrap();
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    let payload = json!({
        "pins": {
            "images": now_ms.saturating_sub(1_000),
            "stream": now_ms + 60_000
        },
        "pro": ["stream"]
    });
    fs::write(
        dir.path().join("edge_state.json"),
        serde_json::to_vec(&payload).unwrap(),
    )
    .unwrap();

    let (tx, _) = broadcast::channel(32);
    let loaded = Edge::new(Some(dir.path().to_path_buf()), tx);
    let pins = loaded.pins();
    assert!(!pins.iter().any(|(label, _)| label == "images"));
    assert!(pins.iter().any(|(label, _)| label == "stream"));
    assert_eq!(loaded.pro_pins(), vec!["stream".to_string()]);
}

fn wait_json(path: &Path, ready: impl Fn(&Value) -> bool) -> Value {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Ok(raw) = fs::read(path)
            && let Ok(doc) = serde_json::from_slice::<Value>(&raw)
            && ready(&doc)
        {
            return doc;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {}",
            path.display()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

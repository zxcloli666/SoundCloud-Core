use crate::support;

use sc_chat::ChatPhase;
use sc_chat::api::wire::RegisterDevice;
use serde_json::json;
use support::{Kit, phase};

#[tokio::test]
async fn every_start_refreshes_the_device_with_its_current_caps() {
    let kit = Kit::signed_in();
    kit.script_ready();
    let runtime = kit.start();
    let mut status = runtime.status();
    phase(&mut status, ChatPhase::Ready).await;
    let device_id = runtime.ready().unwrap().device_id;
    let first = kit.server.calls_to("PUT", "/chat/devices/me");
    assert_eq!(
        first[0].body,
        json!({"app_version": "1.0.0", "caps": ["public_chat"]})
    );
    drop(runtime);

    kit.script_ready();
    let runtime = kit.start_as(RegisterDevice {
        app_version: "2.0.0".into(),
        caps: vec!["voice".into()],
        ..kit.device.clone()
    });
    let mut status = runtime.status();
    phase(&mut status, ChatPhase::Ready).await;

    let refreshed = kit.server.calls_to("PUT", "/chat/devices/me");
    assert_eq!(refreshed.len(), 2);
    assert_eq!(
        refreshed[1].body,
        json!({"app_version": "2.0.0", "caps": ["voice", "public_chat"]})
    );
    assert_eq!(runtime.ready().unwrap().device_id, device_id);
}

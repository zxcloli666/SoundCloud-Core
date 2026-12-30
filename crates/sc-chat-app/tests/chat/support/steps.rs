use sc_chat::testkit::fixtures::device;
use sc_chat::testkit::{DEVICE, ME, START_MS, Server};
use serde_json::{Value, json};

pub(super) fn ready_steps(server: &Server) {
    server.json("GET", "/chat/config", config(true));
    server.json("POST", "/chat/devices", device_view());
    server.json("PUT", "/chat/devices/me", device_view());
}

pub fn config(enabled: bool) -> Value {
    json!({
        "enabled": enabled,
        "access": "all",
        "send_paused": false,
        "hold_max_ms": 20_000,
        "server_now": START_MS,
        "incarnation": "00000000-0000-0000-0000-000000000000",
        "ock_current": 1,
        "limits": {
            "text_max": 4096,
            "embeds_max": 3,
            "group_members_max": 200,
            "devices_max": 10,
            "envelope_max": 65_536,
            "disappearing_ttls": [3_600],
        },
        "user_id": ME,
        "media": {
            "uploads": true,
            "star": true,
            "quota": 1_073_741_824,
            "used": 1_024,
            "limits": {"album_max": 10, "room_album_max": 4},
        },
    })
}

pub fn device_view() -> Value {
    device(DEVICE, START_MS, true, true)
}

pub fn delayed(body: Value) -> (sc_chat::testkit::Step, std::sync::mpsc::Sender<()>) {
    use sc_chat::testkit::Step;
    let (release, receiver) = std::sync::mpsc::channel();
    let receiver = std::sync::Mutex::new(receiver);
    let gate = Step::Run(
        Box::new(move || {
            tokio::task::block_in_place(|| {
                receiver.lock().unwrap().recv_timeout(super::WAIT).unwrap()
            });
        }),
        Box::new(Step::Json(200, body)),
    );
    (gate, release)
}

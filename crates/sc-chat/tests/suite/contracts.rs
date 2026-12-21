use sc_chat::{
    ChatError, ChatStatus, DeleteScope, EmbedKind, EmbedsQuery, GoneEvent, GoneMessage,
    MessageBody, MessageClass, MessageTarget, Mute, RichText, RoomModeration, Tier,
    is_disappearing_ttl,
};
use serde_json::{Value, json};
use uuid::Uuid;

fn to_json<T: serde::Serialize>(value: &T) -> Value {
    serde_json::to_value(value).unwrap()
}

#[test]
fn server_errors_map_to_codes() {
    let busy = ChatError::from_server(&json!({"error": "chat_busy", "retry_ms": 1500}));
    assert_eq!(busy, ChatError::Busy { retry_ms: 1500 });
    assert_eq!(busy.retry_ms(), Some(1500));
    let clock = ChatError::from_server(&json!({"error": "chat_clock", "server_now": 42}));
    assert_eq!(clock, ChatError::Clock { server_now: 42 });
    let seed = "AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE";
    let pow = ChatError::from_server(
        &json!({"error": "chat_pow_required", "v": 1, "seed": seed, "effort": 40}),
    );
    assert_eq!(
        pow,
        ChatError::PowRequired {
            seed: vec![1; 32],
            effort: 40
        }
    );
    assert_eq!(pow.retry_ms(), None);
    let short =
        ChatError::from_server(&json!({"error": "chat_pow_required", "seed": "AQE", "effort": 40}));
    assert_eq!(short, ChatError::Protocol);
    let bad =
        ChatError::from_server(&json!({"error": "chat_pow_required", "seed": "!!", "effort": 40}));
    assert_eq!(bad, ChatError::Protocol);
    let odd = ChatError::from_server(&json!({"error": "nope"}));
    assert_eq!(odd, ChatError::Protocol);
}

#[test]
fn the_device_cap_is_not_the_daily_sign_in_limit() {
    let cap = ChatError::from_server(&json!({"error": "chat_device_cap"}));
    assert_eq!(cap, ChatError::DeviceCap);
    assert_eq!(cap.retry_ms(), None);
    assert_eq!(to_json(&cap), json!({"code": "device_cap"}));
    assert_eq!(
        ChatError::from_server(&json!({"error": "chat_request_limit"})),
        ChatError::RequestLimit
    );
}

#[test]
fn errors_reach_the_webview_tagged_by_code() {
    assert_eq!(
        to_json(&ChatError::SlowMode { retry_ms: 5 }),
        json!({"code": "slow_mode", "retry_ms": 5})
    );
    assert_eq!(
        to_json(&ChatError::SessionBoundOther),
        json!({"code": "session_bound_other"})
    );
}

#[test]
fn tagged_inputs_keep_their_shape() {
    let id = Uuid::nil();
    assert_eq!(to_json(&MessageTarget::Seq(4)), json!({"seq": 4}));
    assert_eq!(
        to_json(&MessageTarget::Pending(id)),
        json!({"pending": id.to_string()})
    );
    assert_eq!(
        to_json(&Mute::Until { at: 9 }),
        json!({"kind": "until", "at": 9})
    );
    assert_eq!(
        to_json(&RoomModeration::Mute {
            user_id: "5".into(),
            seconds: 300
        }),
        json!({"action": "mute", "user_id": "5", "seconds": 300})
    );
    assert_eq!(to_json(&DeleteScope::Everyone), json!("everyone"));
}

#[test]
fn message_bodies_are_tagged_by_type() {
    let body = MessageBody::Text(RichText {
        text: "hi".into(),
        spans: vec![],
    });
    assert_eq!(
        to_json(&body),
        json!({"type": "text", "text": "hi", "spans": []})
    );
    assert_eq!(to_json(&MessageBody::Locked), json!({"type": "locked"}));
}

#[test]
fn gone_events_carry_conversations_and_messages() {
    let id = Uuid::nil();
    let event = GoneEvent {
        conversations: vec![],
        messages: vec![GoneMessage {
            conversation_id: id,
            seq: 3,
        }],
    };
    assert_eq!(
        to_json(&event),
        json!({"conversations": [], "messages": [{"conversation_id": id.to_string(), "seq": 3}]})
    );
}

#[test]
fn status_starts_off() {
    let status = to_json(&ChatStatus::off());
    assert_eq!(status["phase"], json!("off"));
    assert_eq!(status["key_storage"], json!("os"));
}

#[test]
fn classes_match_the_wire() {
    for class in [
        MessageClass::Post,
        MessageClass::Edit,
        MessageClass::React,
        MessageClass::Pin,
        MessageClass::Meta,
        MessageClass::System,
    ] {
        assert_eq!(MessageClass::parse(class.as_str()), Some(class));
        assert_eq!(to_json(&class), json!(class.as_str()));
    }
}

#[test]
fn only_planned_timers_disappear() {
    assert!(is_disappearing_ttl(3_600));
    assert!(is_disappearing_ttl(604_800));
    assert!(!is_disappearing_ttl(60));
    assert_eq!(Tier::Pro.max_bytes(), 24 * 1024);
    assert_eq!(Tier::Relay.max_bytes(), 256 * 1024);
}

#[test]
fn embed_queries_filter_by_kind() {
    let query: EmbedsQuery =
        serde_json::from_value(json!({"kinds": ["track", "room_invite"], "limit": 50})).unwrap();
    assert_eq!(query.kinds, vec![EmbedKind::Track, EmbedKind::RoomInvite]);
    assert_eq!(query.before, None);
    assert_eq!(query.before_position, None);
}

#[test]
fn media_errors_map_from_the_server_and_reach_the_webview() {
    let id = Uuid::from_u128(7);
    let quota = ChatError::from_server(
        &json!({"error": "chat_quota_exceeded", "used": 10, "quota": 1_073_741_824u64}),
    );
    assert_eq!(
        quota,
        ChatError::QuotaExceeded {
            used: 10,
            quota: 1_073_741_824
        }
    );
    assert_eq!(
        to_json(&quota),
        json!({"code": "quota_exceeded", "used": 10, "quota": 1_073_741_824u64})
    );
    let missing = ChatError::from_server(&json!({"error": "chat_media_missing", "ids": [id]}));
    assert_eq!(missing, ChatError::MediaMissing { ids: vec![id] });
    assert_eq!(
        to_json(&missing),
        json!({"code": "media_missing", "ids": [id]})
    );
    for (code, error) in [
        ("chat_media_star_required", ChatError::MediaStarRequired),
        ("chat_room_star_required", ChatError::RoomStarRequired),
        ("chat_media_uploads_paused", ChatError::MediaUploadsPaused),
    ] {
        assert_eq!(ChatError::from_server(&json!({"error": code})), error);
    }
    assert_eq!(
        to_json(&ChatError::RoomStarRequired),
        json!({"code": "room_star_required"})
    );
    let bare = ChatError::from_server(&json!({"error": "chat_media_missing"}));
    assert_eq!(bare, ChatError::MediaMissing { ids: Vec::new() });
}

#[test]
fn room_settings_tell_a_cleared_cover_from_an_untouched_one() {
    use sc_chat::{RoomCover, RoomImages, RoomSettingsPatch};

    let untouched = RoomSettingsPatch {
        title: Some("Night".into()),
        ..RoomSettingsPatch::default()
    };
    let sent = to_json(&untouched);
    assert!(sent.get("cover").is_none() && sent.get("room_images").is_none());

    let cleared = RoomSettingsPatch {
        cover: Some(None),
        room_images: Some(RoomImages::Mods),
        ..RoomSettingsPatch::default()
    };
    assert_eq!(to_json(&cleared)["cover"], Value::Null);
    assert_eq!(to_json(&cleared)["room_images"], json!("mods"));
    let back: RoomSettingsPatch = serde_json::from_value(to_json(&cleared)).unwrap();
    assert_eq!(back, cleared);

    let set = RoomSettingsPatch {
        cover: Some(Some(RoomCover {
            url: "https://i1.sndcdn.com/a.jpg".into(),
            accent: 3,
        })),
        ..RoomSettingsPatch::default()
    };
    assert_eq!(
        to_json(&set)["cover"],
        json!({"url": "https://i1.sndcdn.com/a.jpg", "accent": 3})
    );
    let from_webview: RoomSettingsPatch = serde_json::from_value(json!({"title": null})).unwrap();
    assert_eq!(from_webview.cover, None);
}

use std::time::Duration;

use sc_api::Api;
use sc_api::testing::{Reply, Server, app_builder, endpoints, net};
use sc_chat::{
    ChatError, ConvId, DeliveryState, Embed, EmbedKind, Message, MessageBody, MessagesEvent,
    MessagesOrigin, SystemEvent, SystemKind,
};
use sc_player::Timing as PlayerTiming;
use sc_store::Store;
use serde_json::json;
use uuid::Uuid;

use crate::chat_state::{opened, opening};
use crate::clock::WallClock;
use crate::rules::chat_error_kind;
use crate::types::{RoomChatLink, RoomError, RoomPerks, RoomPhase, RoomRole};
use crate::wire::{WireMember, WirePlayback, WireRoomView};
use crate::{Deps, Rooms, register};

fn sample_view(now: i64) -> WireRoomView {
    WireRoomView {
        code: "K7M2QX".into(),
        host_id: "101".into(),
        version: 1,
        created_at: now,
        members: vec![
            WireMember {
                user_id: "101".into(),
                name: "Host".into(),
                avatar_url: None,
                joined_at: now,
                ready_urn: None,
            },
            WireMember {
                user_id: "102".into(),
                name: "Mod".into(),
                avatar_url: None,
                joined_at: now,
                ready_urn: None,
            },
            WireMember {
                user_id: "103".into(),
                name: "Guest".into(),
                avatar_url: None,
                joined_at: now,
                ready_urn: None,
            },
        ],
        playback: WirePlayback::default(),
        public: false,
        title: None,
        chat_id: None,
        chat_enabled: true,
        moderators: vec!["102".into()],
        muted: Vec::new(),
        banned: None,
        slow_mode_s: 0,
        links: true,
        perks: RoomPerks::default(),
        cover: None,
        room_images: None,
        backdrop: None,
        backdrop_cooldown_until: None,
        online: vec!["101".into(), "102".into(), "103".into()],
        server_now: now,
    }
}

fn suggest_message(conv: ConvId, seq: i64, actor: &str, urn: &str, ts: i64) -> Message {
    Message {
        client_id: Uuid::from_u128(seq as u128),
        seq: Some(seq),
        conversation_id: conv,
        sender: actor.to_owned(),
        sender_device: None,
        mine: false,
        ts,
        body: MessageBody::System(SystemEvent {
            kind: SystemKind::Suggest,
            actor: Some(actor.to_owned()),
            target: None,
            name: None,
            ttl_s: None,
            until: None,
            track: Some(Box::new(Embed {
                kind: EmbedKind::Track,
                urn: urn.to_owned(),
                permalink: String::new(),
                secret_token: None,
                title: "Picked".into(),
                artist: Some("Artist".into()),
                artwork_url: None,
                duration_ms: Some(120_000),
                access: None,
                at_ms: None,
                tracks: Vec::new(),
                room: None,
            })),
            role: None,
            on: None,
        }),
        reply_to: None,
        edited_at: None,
        expires_at: None,
        state: DeliveryState::Sent,
        mentions: Vec::new(),
        mentions_me: false,
        embeds: Vec::new(),
        attachments: Vec::new(),
        forwarded_from: None,
        reactions: Vec::new(),
        local_only: false,
        pinned: false,
    }
}

#[tokio::test]
async fn chat_status_backoff_mod_pick_auto_queue_and_gone() {
    let server = Server::start(|hit| {
        if hit.path.starts_with("/tracks/") {
            let body = json!({
                "id": 77,
                "urn": "soundcloud:tracks:77",
                "title": "Picked",
                "duration": 120_000,
                "user": { "id": 1, "urn": "soundcloud:users:1", "username": "Artist" }
            })
            .to_string();
            return Reply::json(200, &body);
        }
        Reply::json(200, "{}")
    })
    .await;

    let dir = tempfile::tempdir().unwrap();
    let net = net(dir.path());
    let api = Api::new(net, endpoints(&server.base, &server.base, &server.base));
    let store = Store::new(dir.path().join("state"), tokio::runtime::Handle::current());
    let mut builder = app_builder(dir.path());
    let settings = sc_settings::register(&mut builder, &store, None).unwrap();
    sc_api::register(&mut builder, &store, &api).unwrap();
    let auth = sc_auth::register(&mut builder, &store, &api).unwrap();
    let player = sc_player::register(&mut builder, &store, &api, PlayerTiming::default()).unwrap();
    let mut deps = Deps::new(api, auth, player.clone(), settings);
    deps.clock = WallClock::held(1_700_000_000_000);
    let rooms: Rooms = register(&mut builder, deps);
    let _app = builder.build();

    let conv = ConvId::from_u128(9);
    {
        let mut data = rooms.data();
        data.phase = RoomPhase::Live;
        data.self_id = Some("101".into());
        data.role = Some(RoomRole::Host);
        data.room = Some(sample_view(1_700_000_000_000));
        data.chat = opened(&opening("K7M2QX".into()), "K7M2QX", conv);
        data.chat_failures = 3;
        data.last_chat_ready = false;
    }

    rooms.on_chat_status_changed();
    assert_eq!(rooms.data().chat_failures, 3);

    let batch = MessagesEvent {
        conversation_id: conv,
        origin: MessagesOrigin::Sync,
        messages: vec![
            suggest_message(conv, 1, "103", "soundcloud:tracks:88", 1_700_000_000_000),
            suggest_message(conv, 2, "102", "soundcloud:tracks:77", 1_700_000_000_000),
        ],
    };
    rooms.on_chat_messages(&batch);

    let state = rooms.state();
    assert_eq!(state.suggestions.len(), 2);
    assert!(!state.suggestions[0].auto_queued);
    assert!(state.suggestions[1].auto_queued);

    for _ in 0..100 {
        if !player.queue().tracks.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(player.queue().tracks, vec!["soundcloud:tracks:77"]);

    rooms.on_chat_gone(&[conv]);
    assert!(rooms.chat_state().purged);
    assert!(!rooms.chat_state().shows_thread);
    assert_eq!(rooms.chat_state().link, RoomChatLink::Open);

    assert_eq!(chat_error_kind(&ChatError::NotMember), RoomError::NotMember);
    assert_eq!(
        chat_error_kind(&ChatError::Busy { retry_ms: 500 }),
        RoomError::Busy
    );
    assert_eq!(
        chat_error_kind(&ChatError::RoomStarRequired),
        RoomError::StarRequired
    );
    assert_eq!(
        chat_error_kind(&ChatError::BackdropCooldown { until: 10_000 }),
        RoomError::BackdropCooldown
    );
    assert_eq!(
        chat_error_kind(&ChatError::MediaStarRequired),
        RoomError::MediaStarRequired
    );
    assert_eq!(
        chat_error_kind(&ChatError::BackdropStarRequired),
        RoomError::BackdropStarRequired
    );
    assert_eq!(
        chat_error_kind(&ChatError::MediaUploadsPaused),
        RoomError::MediaUploadsPaused
    );
    assert_eq!(
        chat_error_kind(&ChatError::QuotaExceeded { used: 1, quota: 2 }),
        RoomError::QuotaExceeded
    );
    assert_eq!(
        chat_error_kind(&ChatError::MediaMissing { ids: Vec::new() }),
        RoomError::MediaMissing
    );
    assert_eq!(chat_error_kind(&ChatError::NotReady), RoomError::NotReady);
    assert_eq!(chat_error_kind(&ChatError::Protocol), RoomError::Generic);
}

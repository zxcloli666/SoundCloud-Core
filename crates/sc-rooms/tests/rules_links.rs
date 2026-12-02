use sc_chat::{ConversationKind, Embed, EmbedKind, RoomImages, SystemEvent, SystemKind};
use sc_rooms::rules::{
    NEW_MEMBER_MS, RoomRowKind, can_forward_from, clean_code, clean_title, has_link, link_block,
    links_off, links_open_at, moderator_pick, normalize_code, resolve_images_policy, room_row_kind,
    seats_state,
};
use sc_rooms::wire::{WireMember, WireOpenPage, WirePlayback, WireRoomView};
use sc_rooms::{RoomLinkBlock, RoomPerks, RoomPlaybackStatus, RoomSeatsState};
use serde_json::json;

fn base_room() -> WireRoomView {
    WireRoomView {
        code: "K7M2QX".into(),
        host_id: "host".into(),
        version: 1,
        created_at: 0,
        members: vec![
            WireMember {
                user_id: "host".into(),
                name: "Host".into(),
                avatar_url: None,
                joined_at: 1_000,
                ready_urn: None,
            },
            WireMember {
                user_id: "mod".into(),
                name: "Mod".into(),
                avatar_url: None,
                joined_at: 2_000,
                ready_urn: None,
            },
            WireMember {
                user_id: "guest".into(),
                name: "Guest".into(),
                avatar_url: None,
                joined_at: 5_000,
                ready_urn: None,
            },
        ],
        playback: WirePlayback::default(),
        public: false,
        title: None,
        chat_id: None,
        chat_enabled: true,
        moderators: vec!["mod".into()],
        muted: Vec::new(),
        banned: None,
        slow_mode_s: 0,
        links: true,
        perks: RoomPerks::default(),
        cover: None,
        room_images: None,
        backdrop: None,
        backdrop_cooldown_until: None,
        online: vec!["host".into(), "mod".into(), "guest".into()],
        server_now: 5_000,
    }
}

#[test]
fn links_rules_match_old_spec() {
    assert!(has_link("see https://example.com/a"));
    assert!(has_link("HTTP://EXAMPLE.COM"));
    assert!(has_link("join scd://invite?token=abc"));
    assert!(has_link("go to www.example.com now"));
    assert!(!has_link("no links here, only a dot.com word"));
    assert!(!has_link("mail me at me@www.example.com"));
    assert!(!has_link("https://"));

    let mut off = base_room();
    off.links = false;
    assert!(links_off(&off, Some("guest")));
    assert!(!links_off(&off, Some("host")));
    assert!(!links_off(&off, Some("mod")));
    assert!(!links_off(&base_room(), Some("guest")));

    let mut open = base_room();
    open.public = true;
    assert_eq!(links_open_at(&open, Some("guest")), 5_000 + NEW_MEMBER_MS);
    assert_eq!(links_open_at(&open, Some("host")), 0);
    assert_eq!(links_open_at(&open, Some("mod")), 0);
    assert_eq!(links_open_at(&open, Some("stranger")), 0);
    assert_eq!(links_open_at(&base_room(), Some("guest")), 0);

    assert_eq!(
        link_block(&open, Some("guest"), 5_000 + NEW_MEMBER_MS - 1),
        Some(RoomLinkBlock::New)
    );
    assert_eq!(
        link_block(&open, Some("guest"), 5_000 + NEW_MEMBER_MS),
        None
    );
    let mut open_off = open.clone();
    open_off.links = false;
    assert_eq!(
        link_block(&open_off, Some("guest"), 0),
        Some(RoomLinkBlock::Off)
    );
    assert_eq!(link_block(&off, Some("mod"), 0), None);
}

#[test]
fn titles_codes_seats_images_and_lenient_wire_enums() {
    assert_eq!(
        clean_title("\u{202e}  late\tnight \n\u{2060}mix "),
        "late night mix"
    );
    assert_eq!(clean_title(&"x".repeat(60)).len(), 48);
    assert_eq!(clean_title("   "), "");
    assert_eq!(clean_title(&"🎧".repeat(50)).chars().count(), 48);
    assert_eq!(clean_title("a\u{feff}b\u{0085}c\u{00a0}d"), "ab c d");
    assert_eq!(clean_code("k7-m2q0x!"), "K7M2QX");
    assert_eq!(normalize_code("k7m-2qx"), Some("K7M2QX".into()));
    assert_eq!(normalize_code("K7M2Q0"), None);
    assert!(!can_forward_from(ConversationKind::Room));
    assert!(!can_forward_from(ConversationKind::Public));
    assert!(can_forward_from(ConversationKind::Direct));
    assert_eq!(seats_state(5, 10), RoomSeatsState::Open);
    assert_eq!(seats_state(10, 10), RoomSeatsState::Full);
    assert_eq!(seats_state(11, 10), RoomSeatsState::Over);
    assert_eq!(resolve_images_policy(None, true), RoomImages::Mods);
    assert_eq!(
        resolve_images_policy(Some(RoomImages::Members), true),
        RoomImages::Mods
    );
    assert_eq!(resolve_images_policy(None, false), RoomImages::Members);

    let view: WireRoomView = serde_json::from_value(json!({
        "code": "K7M2QX",
        "hostId": "101",
        "version": 1,
        "createdAt": 1000,
        "playback": { "status": "buffering_v2" },
        "roomImages": "subscribers_only",
        "backdrop": { "kind": "video_future", "url": "x" },
        "cover": { "kind": "future_cover" }
    }))
    .unwrap();
    assert_eq!(view.playback.status, RoomPlaybackStatus::Idle);
    assert_eq!(view.room_images, None);
    assert_eq!(view.backdrop, None);
    assert_eq!(view.cover, None);

    let page: WireOpenPage = serde_json::from_value(json!({
        "collection": [{
            "hostId": "101",
            "hostName": "Host",
            "status": "unknown_status",
            "listeners": 2,
            "capacity": 10,
            "full": false,
            "backdrop": { "kind": "future" },
            "createdAt": 1000
        }]
    }))
    .unwrap();
    assert_eq!(page.collection.len(), 1);
    assert_eq!(page.collection[0].status, RoomPlaybackStatus::Idle);
    assert_eq!(page.collection[0].backdrop, None);
}

#[test]
fn room_rows_and_moderator_picks() {
    let track = Embed {
        kind: EmbedKind::Track,
        urn: "soundcloud:tracks:1".into(),
        permalink: String::new(),
        secret_token: None,
        title: "Song".into(),
        artist: None,
        artwork_url: None,
        duration_ms: None,
        access: None,
        at_ms: None,
        tracks: Vec::new(),
        room: None,
    };
    let event = |kind, actor: Option<&str>, target: Option<&str>, with_track: bool| SystemEvent {
        kind,
        actor: actor.map(str::to_owned),
        target: target.map(str::to_owned),
        name: None,
        ttl_s: None,
        until: None,
        track: with_track.then(|| Box::new(track.clone())),
        role: None,
        on: None,
    };
    assert_eq!(
        room_row_kind(&event(SystemKind::Track, None, None, true)),
        Some(RoomRowKind::Track)
    );
    assert_eq!(
        room_row_kind(&event(SystemKind::Suggest, Some("mod"), None, true)),
        Some(RoomRowKind::Suggest)
    );
    assert_eq!(
        room_row_kind(&event(
            SystemKind::Moderator,
            Some("host"),
            Some("mod"),
            false
        )),
        Some(RoomRowKind::Moderator)
    );
    assert_eq!(
        room_row_kind(&event(SystemKind::Other, Some("mod"), None, true)),
        None
    );
    let room = base_room();
    assert!(moderator_pick(
        &room,
        &event(SystemKind::Suggest, Some("mod"), None, true)
    ));
    assert!(!moderator_pick(
        &room,
        &event(SystemKind::Suggest, Some("guest"), None, true)
    ));
    assert!(!moderator_pick(
        &room,
        &event(SystemKind::Suggest, Some("host"), None, true)
    ));
    assert!(!moderator_pick(
        &room,
        &event(SystemKind::Track, Some("mod"), None, true)
    ));
}

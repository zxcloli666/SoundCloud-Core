use sc_chat::{ConvId, MemberRole};
use sc_rooms::chat_state::{
    RoomChatStep, RoomChatWish, exited, gone, moved, next_step, opened, opening, refused,
    retry_delay, shows_thread,
};
use sc_rooms::rules::{
    RoomChange, chat_members, clean_title, exit_of, exit_toast_key, member_actions, muted_until,
    next_host, ordered_members, room_changes,
};
use sc_rooms::wire::{WireMember, WireMute, WirePlayback, WireRoomView};
use sc_rooms::{
    RoomChatLink, RoomChatState, RoomExit, RoomMemberActions, RoomModAction, RoomPerks,
};

fn base_room() -> WireRoomView {
    WireRoomView {
        code: "K7M2QX".into(),
        host_id: "101".into(),
        version: 1,
        created_at: 1_000_000,
        members: vec![
            WireMember {
                user_id: "101".into(),
                name: "Ann".into(),
                avatar_url: None,
                joined_at: 1_000_000,
                ready_urn: None,
            },
            WireMember {
                user_id: "102".into(),
                name: "Bob".into(),
                avatar_url: None,
                joined_at: 1_001_000,
                ready_urn: None,
            },
            WireMember {
                user_id: "103".into(),
                name: "Cat".into(),
                avatar_url: None,
                joined_at: 1_002_000,
                ready_urn: None,
            },
        ],
        playback: WirePlayback::default(),
        public: false,
        title: None,
        chat_id: None,
        chat_enabled: true,
        moderators: Vec::new(),
        muted: Vec::new(),
        banned: Some(Vec::new()),
        slow_mode_s: 0,
        links: true,
        perks: RoomPerks::default(),
        cover: None,
        room_images: None,
        backdrop: None,
        backdrop_cooldown_until: None,
        online: vec!["101".into(), "102".into(), "103".into()],
        server_now: 1_002_000,
    }
}

#[test]
fn scenario_rename_mute_moderators_banned_handoff_and_rejoin() {
    let mut room = base_room();
    assert_eq!(
        ordered_members(&room)
            .into_iter()
            .map(|m| m.name)
            .collect::<Vec<_>>(),
        vec!["Ann", "Bob", "Cat"]
    );
    assert_eq!(
        member_actions(&room, Some("101"), "103"),
        Some(RoomMemberActions {
            kick: true,
            mute: true,
            ban: true,
            moderator: Some(RoomModAction::Add),
            moderators_full: false,
        })
    );
    assert_eq!(member_actions(&room, Some("102"), "103"), None);

    let prev = room.clone();
    room.title = Some(clean_title("  Night\u{200b}   drive  "));
    room.code = "PUB777".into();
    room.muted.push(WireMute {
        user_id: "103".into(),
        until_ms: 1_302_000,
    });
    assert_eq!(muted_until(&room, Some("103"), 1_002_000), Some(1_302_000));
    let changes = room_changes(&prev, &room, Some("103"), 1_002_000);
    assert!(changes.contains(&RoomChange::Moved {
        code: "PUB777".into()
    }));
    assert!(changes.contains(&RoomChange::Renamed {
        title: Some("Night drive".into())
    }));
    assert!(changes.contains(&RoomChange::Muted { until: 1_302_000 }));

    let mut unmuted = room.clone();
    unmuted.muted.clear();
    assert!(room_changes(&room, &unmuted, Some("103"), 1_002_000).contains(&RoomChange::Unmuted));
    assert_eq!(muted_until(&room, Some("103"), 1_302_001), None);

    let mut with_mod = unmuted.clone();
    with_mod.moderators.push("102".into());
    assert!(
        room_changes(&unmuted, &with_mod, Some("102"), 1_002_000)
            .contains(&RoomChange::Moderator { on: true })
    );
    assert!(
        room_changes(&with_mod, &unmuted, Some("102"), 1_002_000)
            .contains(&RoomChange::Moderator { on: false })
    );
    assert_eq!(
        member_actions(&with_mod, Some("102"), "103"),
        Some(RoomMemberActions {
            kick: true,
            mute: true,
            ban: false,
            moderator: None,
            moderators_full: false,
        })
    );
    assert_eq!(member_actions(&with_mod, Some("102"), "101"), None);
    assert_eq!(member_actions(&with_mod, Some("103"), "102"), None);
    assert_eq!(
        member_actions(&with_mod, Some("101"), "102").and_then(|a| a.moderator),
        Some(RoomModAction::Remove)
    );
    assert_eq!(
        chat_members(&with_mod)
            .into_iter()
            .map(|m| (m.user.name, m.role))
            .collect::<Vec<_>>(),
        vec![
            ("Ann".into(), MemberRole::Owner),
            ("Bob".into(), MemberRole::Admin),
            ("Cat".into(), MemberRole::Member),
        ]
    );

    let mut full_mods = with_mod.clone();
    full_mods.perks.mods_max = 1;
    assert_eq!(
        member_actions(&full_mods, Some("101"), "103").map(|a| a.moderators_full),
        Some(true)
    );

    let mut member_view = with_mod.clone();
    member_view.banned = None;
    assert_eq!(with_mod.banned, Some(Vec::new()));
    assert_eq!(member_view.banned, None);

    assert_eq!(
        next_host(&with_mod, "101").map(|m| m.user_id.as_str()),
        Some("102")
    );
    let mut after_handoff = with_mod.clone();
    after_handoff.host_id = "102".into();
    after_handoff.moderators.clear();
    after_handoff.members.retain(|m| m.user_id != "101");
    assert!(
        room_changes(&with_mod, &after_handoff, Some("102"), 1_002_000).contains(
            &RoomChange::Handoff {
                host_id: "102".into(),
                name: "Bob".into(),
                mine: true,
            }
        )
    );
    assert!(
        room_changes(&with_mod, &after_handoff, Some("103"), 1_002_000).contains(
            &RoomChange::Handoff {
                host_id: "102".into(),
                name: "Bob".into(),
                mine: false,
            }
        )
    );
}

#[test]
fn exits_chat_state_rejoin_and_system_rows() {
    assert_eq!(
        exit_of(404, Some("room_not_member"), false),
        Some(RoomExit::Evicted)
    );
    assert_eq!(
        exit_of(404, Some("room_not_member"), true),
        Some(RoomExit::Kicked)
    );
    assert_eq!(exit_of(404, Some("not_found"), true), Some(RoomExit::Ended));
    assert_eq!(exit_of(503, None, true), None);

    assert_eq!(
        exit_toast_key(RoomExit::Ended, true, true),
        Some("rooms.room_toast_ended")
    );
    assert_eq!(
        exit_toast_key(RoomExit::Ended, false, true),
        Some("rooms.toast_ended")
    );
    assert_eq!(exit_toast_key(RoomExit::Ended, false, false), None);
    assert_eq!(
        exit_toast_key(RoomExit::Kicked, false, true),
        Some("rooms.room_toast_kicked")
    );
    assert_eq!(
        exit_toast_key(RoomExit::Evicted, true, true),
        Some("rooms.toast_evicted")
    );

    assert_eq!(retry_delay(Some("not_member"), None, 0), 1_500);
    assert_eq!(retry_delay(Some("not_member"), None, 3), 12_000);
    assert_eq!(retry_delay(Some("busy"), Some(500), 0), 1_500);
    assert_eq!(retry_delay(Some("busy"), Some(4_000), 1), 8_000);
    assert_eq!(retry_delay(None, None, 0), 15_000);
    assert_eq!(retry_delay(None, None, 50), 120_000);
    let total: u64 = (0..20)
        .map(|f| retry_delay(Some("not_member"), None, f))
        .sum();
    assert!(total > 25 * 60_000);

    let conv = ConvId::from_u128(1);
    let open = opened(&opening("K7M2QX".into()), "K7M2QX", conv);
    assert!(shows_thread(&open));
    assert_eq!(next_step(&open, None), RoomChatStep::Clear);
    assert_eq!(
        next_step(
            &open,
            Some(&RoomChatWish {
                code: "PUB777".into(),
                chat_id: Some(conv)
            })
        ),
        RoomChatStep::Move {
            code: "PUB777".into()
        }
    );
    let moved_chat = moved(&open, "PUB777".into());
    let kicked = gone(&exited(&moved_chat, RoomExit::Kicked), &[conv]);
    assert!(kicked.purged);
    assert!(!shows_thread(&kicked));
    assert_eq!(next_step(&kicked, None), RoomChatStep::None);
    assert_eq!(
        next_step(
            &kicked,
            Some(&RoomChatWish {
                code: "PUB777".into(),
                chat_id: Some(conv)
            })
        ),
        RoomChatStep::Open {
            code: "PUB777".into()
        }
    );
    let rejoined = opened(&opening("PUB777".into()), "PUB777", conv);
    assert_eq!(rejoined.exit, None);
    assert!(shows_thread(&rejoined));
    assert_eq!(
        refused(&opening("K7M2QX".into()), "K7M2QX", true).link,
        RoomChatLink::Off
    );
    assert_eq!(
        opened(&opening("OTHER1".into()), "K7M2QX", conv).link,
        RoomChatLink::Opening
    );
    assert_eq!(RoomChatState::default().link, RoomChatLink::Idle);
}

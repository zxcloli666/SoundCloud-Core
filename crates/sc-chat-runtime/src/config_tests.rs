use sc_chat::Access;
use sc_chat::api::wire::{ConfigView, LimitsView, MediaConfigView, MediaLimitsView};
use uuid::Uuid;

use super::config_of;

fn star_view() -> ConfigView {
    ConfigView {
        enabled: true,
        access: "all".into(),
        send_paused: false,
        hold_max_ms: 20_000,
        server_now: 42,
        incarnation: Uuid::nil(),
        ock_current: 1,
        limits: LimitsView {
            text_max: 4096,
            embeds_max: 3,
            group_members_max: 200,
            devices_max: 10,
            envelope_max: 65_536,
            disappearing_ttls: vec![3_600, 86_400, 604_800],
        },
        user_id: Some("100".into()),
        media: MediaConfigView {
            uploads: true,
            star: true,
            quota: 1_073_741_824,
            used: 7_340_032,
            limits: MediaLimitsView {
                image_max_bytes: 614_400,
                thumb_max_bytes: 32_768,
                avatar_max_bytes: 65_536,
                album_max: 10,
                room_album_max: 4,
                restore_window_s: 15,
            },
        },
    }
}

#[test]
fn server_config_maps_to_the_client_config() {
    let config = config_of(star_view());
    assert_eq!(config.access, Access::All);
    assert_eq!(config.limits.group_members_max, 200);
    assert_eq!(config.limits.disappearing_ttls, [3_600, 86_400, 604_800]);
    assert!(config.media.uploads);
    assert!(config.media.star);
    assert_eq!(config.media.used, 7_340_032);
    assert_eq!(config.media.limits.room_album_max, 4);
    let beta = config_of(ConfigView {
        enabled: false,
        access: "beta".into(),
        send_paused: true,
        hold_max_ms: 15_000,
        server_now: 7,
        incarnation: Uuid::nil(),
        ock_current: 2,
        limits: LimitsView {
            text_max: 1,
            embeds_max: 1,
            group_members_max: 1,
            devices_max: 1,
            envelope_max: 1,
            disappearing_ttls: Vec::new(),
        },
        user_id: None,
        media: MediaConfigView::default(),
    });
    assert_eq!(beta.access, Access::Beta);
    assert!(!beta.media.uploads);
    assert!(!beta.media.star);
    assert!(beta.send_paused);
    assert_eq!(beta.ock_current, 2);
}

use crate::common;

use std::sync::{Arc, Mutex};

use common::START_SECS;
use common::star::{StarRig, wait_count};
use common::star_data::{Sub, World, gone, ok};
use sc_api::testing::{Hit, Reply};
use sc_pay::{PayArtistView, PayAuraId, PayLoadState, PayProfileView, VIEWER_AURA_KEY};
use serde_json::{Value, json};

const MONTH: i64 = 2_629_800;
const OWN: &str = "pay_profile:soundcloud:users:7";

fn catalog(
    puts: &Arc<Mutex<Vec<Value>>>,
    put_status: &Arc<Mutex<u16>>,
) -> impl Fn(&Hit) -> Reply + Send + Sync + use<> {
    let (puts, put_status) = (puts.clone(), put_status.clone());
    move |hit| {
        let path = hit.path.split('?').next().unwrap_or("");
        match (hit.method.as_str(), path) {
            ("PUT", "/me/aura") => {
                let body: Value = serde_json::from_str(&hit.body).unwrap();
                puts.lock().unwrap().push(body.clone());
                Reply::json(*put_status.lock().unwrap(), &body.to_string())
            }
            (_, "/users/soundcloud%3Ausers%3A7/aura") => {
                ok(&json!({ "aura_id": "magma", "custom_hex": null }))
            }
            (_, "/users/soundcloud%3Ausers%3A9/subscription") => {
                ok(&json!({ "premium": true, "starSince": START_SECS - 7 * MONTH }))
            }
            (_, "/users/soundcloud%3Ausers%3A9/aura") => {
                ok(&json!({ "aura_id": "ocean", "custom_hex": null }))
            }
            (_, "/users/soundcloud%3Ausers%3A11/subscription") => ok(&json!({ "premium": true })),
            (_, "/users/soundcloud%3Ausers%3A11/aura") => {
                ok(&json!({ "aura_id": "custom", "custom_hex": "#336699" }))
            }
            (_, p) if p.ends_with("/subscription") => ok(&json!({ "premium": false })),
            (_, "/artists/a1/star") => {
                ok(&json!({ "premium": true, "aura_id": "forest", "custom_hex": null }))
            }
            (_, "/artists/a2/star") => ok(&json!({ "premium": false })),
            _ => gone(hit),
        }
    }
}

async fn rig(
    premium: bool,
    put_status: u16,
) -> (
    tempfile::TempDir,
    StarRig,
    Arc<Mutex<Vec<Value>>>,
    Arc<Mutex<u16>>,
) {
    let dir = tempfile::tempdir().unwrap();
    let puts = Arc::new(Mutex::new(Vec::new()));
    let status = Arc::new(Mutex::new(put_status));
    let world = World::new(&Sub::free());
    let rig = StarRig::start(
        dir.path(),
        START_SECS,
        world.handler(),
        catalog(&puts, &status),
    )
    .await;
    rig.premium
        .store(premium, std::sync::atomic::Ordering::SeqCst);
    rig.sign_in().await;
    rig.wait_slice::<Value>("auth.session", |v| v["user"].is_object())
        .await;
    (dir, rig, puts, status)
}

fn key(id: u32) -> String {
    format!("pay_profile:soundcloud:users:{id}")
}

#[tokio::test]
async fn other_profiles_show_star_tier_and_aura_and_plain_ones_follow_the_viewer() {
    let (_dir, rig, _, _) = rig(false, 200).await;
    rig.call("pay.profile_load", json!({ "urn": "soundcloud:users:9" }))
        .await;
    let star: PayProfileView = rig.slice(&key(9));
    assert!(star.has_star && !star.own && !star.editable);
    assert_eq!((star.tier, star.aura.id), (2, PayAuraId::Ocean));
    assert!(star.aura.name_gradient.contains("#bae6fd"));
    assert_eq!(star.custom_hex, "#a855f7");

    rig.call("pay.profile_load", json!({ "urn": "soundcloud:users:10" }))
        .await;
    let plain: PayProfileView = rig.slice(&key(10));
    assert!(!plain.has_star);
    assert_eq!((plain.tier, plain.aura.id), (0, PayAuraId::Aurora));

    rig.call("pay.set_viewer_accent", json!({ "hex": "#FF0000" }))
        .await;
    let plain: PayProfileView = rig.slice(&key(10));
    assert_eq!(
        (plain.aura.id, plain.aura.accent.clone()),
        (PayAuraId::Custom, vec![255, 0, 0])
    );
    assert_eq!(
        rig.slice::<sc_pay::PayAura>(VIEWER_AURA_KEY).accent,
        vec![255, 0, 0]
    );
    assert_eq!(
        rig.slice::<PayProfileView>(&key(9)).aura.id,
        PayAuraId::Ocean
    );

    rig.call("pay.profile_load", json!({ "urn": "soundcloud:users:11" }))
        .await;
    let custom: PayProfileView = rig.slice(&key(11));
    assert_eq!(custom.aura.orbs, vec!["#336699", "#668cb3", "#214263"]);
    assert_eq!(custom.custom_hex, "#336699");
    assert!(custom.aura.name_gradient.contains("#99b3cc"));
}

#[tokio::test]
async fn profiles_are_fresh_for_five_minutes_and_failures_fall_back() {
    let (_dir, rig, _, _) = rig(false, 200).await;
    for _ in 0..2 {
        rig.call("pay.profile_load", json!({ "urn": "soundcloud:users:9" }))
            .await;
    }
    assert_eq!(
        rig.catalog_server
            .count("/users/soundcloud%3Ausers%3A9/subscription"),
        1
    );
    rig.clock.advance(5 * 60_000);
    rig.call("pay.profile_load", json!({ "urn": "soundcloud:users:9" }))
        .await;
    assert_eq!(
        rig.catalog_server
            .count("/users/soundcloud%3Ausers%3A9/subscription"),
        2
    );

    rig.call("pay.profile_load", json!({ "urn": "soundcloud:users:77" }))
        .await;
    let missing: PayProfileView = rig.slice(&key(77));
    assert_eq!(missing.state, PayLoadState::Ready);
    assert!(!missing.has_star);
    rig.call("pay.artist_load", json!({ "id": "zz" })).await;
    let failed: PayArtistView = rig.slice("pay_artist:zz");
    assert_eq!(failed.state, PayLoadState::Failed);
    assert!(!failed.has_star);
}

#[tokio::test]
async fn artist_star_and_aura() {
    let (_dir, rig, _, _) = rig(false, 200).await;
    rig.call("pay.artist_load", json!({ "id": "a1" })).await;
    let star: PayArtistView = rig.slice("pay_artist:a1");
    assert!(star.has_star);
    assert_eq!(star.aura.id, PayAuraId::Forest);
    rig.call("pay.artist_load", json!({ "id": "a2" })).await;
    let plain: PayArtistView = rig.slice("pay_artist:a2");
    assert!(!plain.has_star);
    assert_eq!(plain.aura.id, PayAuraId::Aurora);
}

#[tokio::test]
async fn the_own_aura_is_saved_once_after_the_debounce_and_hex_is_checked() {
    let (_dir, rig, puts, _) = rig(true, 200).await;
    rig.call("pay.profile_load", json!({ "urn": "soundcloud:users:7" }))
        .await;
    let own: PayProfileView = rig.slice(OWN);
    assert!(own.own && own.editable && own.has_star);
    assert_eq!(own.aura.id, PayAuraId::Magma);

    rig.call("pay.aura_pick", json!({ "id": "sunset" })).await;
    rig.call("pay.aura_pick", json!({ "id": "cyber" })).await;
    let own: PayProfileView = rig.slice(OWN);
    assert_eq!((own.aura.id, own.saving), (PayAuraId::Cyber, true));
    assert!(puts.lock().unwrap().is_empty());

    rig.clock.wait_sleep(500).await;
    rig.clock.advance(500);
    wait_count(&rig.catalog_server, "/me/aura", 1).await;
    rig.wait_slice::<PayProfileView>(OWN, |v| !v.saving).await;
    assert_eq!(
        *puts.lock().unwrap(),
        vec![json!({ "aura_id": "cyber", "custom_hex": null })]
    );

    for bad in ["red", "#12", "#gggggg", "#1234567"] {
        let err = rig
            .app
            .dispatch("pay.aura_pick_custom", json!({ "hex": bad }))
            .await
            .unwrap_err();
        assert_eq!(err.code, "bad_hex");
    }
    let err = rig
        .app
        .dispatch("pay.aura_pick", json!({ "id": "custom" }))
        .await
        .unwrap_err();
    assert_eq!(err.code, "bad_aura");
    rig.call("pay.aura_pick_custom", json!({ "hex": "#A855F7" }))
        .await;
    rig.clock.wait_sleep(500).await;
    rig.clock.advance(500);
    wait_count(&rig.catalog_server, "/me/aura", 2).await;
    assert_eq!(
        puts.lock().unwrap()[1],
        json!({ "aura_id": "custom", "custom_hex": "#a855f7" })
    );
    let own = rig.wait_slice::<PayProfileView>(OWN, |v| !v.saving).await;
    assert_eq!(
        (own.aura.id, own.custom_hex.as_str()),
        (PayAuraId::Custom, "#a855f7")
    );
}

#[tokio::test]
async fn a_failed_save_is_flagged_and_the_server_aura_comes_back() {
    let (_dir, rig, puts, _) = rig(true, 500).await;
    rig.call("pay.profile_load", json!({ "urn": "soundcloud:users:7" }))
        .await;
    rig.call("pay.aura_pick", json!({ "id": "void" })).await;
    rig.clock.wait_sleep(500).await;
    rig.clock.advance(500);
    let own = rig
        .wait_slice::<PayProfileView>(OWN, |v| v.save_failed && v.aura.id == PayAuraId::Magma)
        .await;
    assert!(!own.saving);
    assert_eq!(puts.lock().unwrap().len(), 1);
    assert_eq!(
        rig.catalog_server
            .count("/users/soundcloud%3Ausers%3A7/aura"),
        2
    );
}

#[tokio::test]
async fn picking_needs_star_and_logout_drops_every_entry() {
    let (_dir, rig, _, _) = rig(false, 200).await;
    let err = rig
        .app
        .dispatch("pay.aura_pick", json!({ "id": "void" }))
        .await
        .unwrap_err();
    assert_eq!(err.code, "star_required");
    rig.call("pay.profile_load", json!({ "urn": "soundcloud:users:7" }))
        .await;
    assert!(!rig.slice::<PayProfileView>(OWN).has_star);
    rig.call("pay.profile_load", json!({ "urn": "soundcloud:users:9" }))
        .await;
    rig.call("pay.artist_load", json!({ "id": "a1" })).await;
    let all = |rig: &StarRig| {
        rig.app
            .snapshot(&["pay_profile:".to_string(), "pay_artist:".to_string()])
            .slices
            .len()
    };
    assert_eq!(all(&rig), 3);
    rig.call("auth.logout", json!(null)).await;
    rig.settle().await;
    assert_eq!(all(&rig), 0);
}

#[tokio::test]
async fn the_profile_cache_keeps_the_newest_sixty_four() {
    let (_dir, rig, _, _) = rig(false, 200).await;
    for id in 100..170u32 {
        rig.call(
            "pay.profile_load",
            json!({ "urn": format!("soundcloud:users:{id}") }),
        )
        .await;
        rig.clock.advance(1);
    }
    let count = rig.app.snapshot(&["pay_profile:".to_string()]).slices.len();
    assert_eq!(count, 64);
    assert!(rig.app.snapshot(&[key(169)]).slices.len() == 1);
    assert!(rig.app.snapshot(&[key(100)]).slices.is_empty());
}

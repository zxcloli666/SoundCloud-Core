use crate::common;

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use common::START_SECS;
use common::star::{StarRig, wait_count};
use common::star_data::{Sub, World, gone, ok};
use sc_api::testing::{Gate, Hit, Reply};
use sc_pay::{PayAuraId, PayProfileView};
use serde_json::{Value, json};

const OWN: &str = "pay_profile:soundcloud:users:7";

fn catalog(
    puts: &Arc<Mutex<Vec<Value>>>,
    gate: Option<Gate>,
) -> impl Fn(&Hit) -> Reply + Send + Sync + use<> {
    let puts = puts.clone();
    move |hit| {
        let path = hit.path.split('?').next().unwrap_or("");
        match (hit.method.as_str(), path) {
            ("PUT", "/me/aura") => {
                let body: Value = serde_json::from_str(&hit.body).unwrap();
                let first = {
                    let mut puts = puts.lock().unwrap();
                    puts.push(body.clone());
                    puts.len() == 1
                };
                let reply = ok(&body);
                match (&gate, first) {
                    (Some(gate), true) => reply.until(gate),
                    _ => reply,
                }
            }
            (_, "/users/soundcloud%3Ausers%3A7/aura") => {
                ok(&json!({ "aura_id": "magma", "custom_hex": null }))
            }
            _ => gone(hit),
        }
    }
}

async fn start(
    premium: bool,
    puts: &Arc<Mutex<Vec<Value>>>,
    gate: Option<Gate>,
) -> (tempfile::TempDir, StarRig) {
    let dir = tempfile::tempdir().unwrap();
    let world = World::new(&Sub::free());
    let rig = StarRig::start(dir.path(), START_SECS, world.handler(), catalog(puts, gate)).await;
    rig.premium.store(premium, Ordering::SeqCst);
    rig.sign_in().await;
    rig.wait_slice::<Value>("auth.session", |v| v["user"].is_object())
        .await;
    rig.call("pay.profile_load", json!({ "urn": "soundcloud:users:7" }))
        .await;
    (dir, rig)
}

async fn flush_debounce(rig: &StarRig, puts: usize) {
    rig.clock.wait_sleep(500).await;
    rig.clock.advance(500);
    wait_count(&rig.catalog_server, "/me/aura", puts).await;
}

#[tokio::test]
async fn the_custom_color_survives_saving_a_preset() {
    let puts = Arc::new(Mutex::new(Vec::new()));
    let (_dir, rig) = start(true, &puts, None).await;
    rig.call("pay.aura_pick_custom", json!({ "hex": "#123456" }))
        .await;
    flush_debounce(&rig, 1).await;
    rig.wait_slice::<PayProfileView>(OWN, |v| !v.saving).await;
    rig.call("pay.aura_pick", json!({ "id": "ocean" })).await;
    flush_debounce(&rig, 2).await;
    let own = rig
        .wait_slice::<PayProfileView>(OWN, |v| !v.saving && v.aura.id == PayAuraId::Ocean)
        .await;
    assert_eq!(own.custom_hex, "#123456");
}

#[tokio::test]
async fn saves_go_out_in_order_one_at_a_time() {
    let puts = Arc::new(Mutex::new(Vec::new()));
    let gate = Gate::closed();
    let (_dir, rig) = start(true, &puts, Some(gate.clone())).await;
    rig.call("pay.aura_pick", json!({ "id": "cyber" })).await;
    flush_debounce(&rig, 1).await;
    rig.call("pay.aura_pick", json!({ "id": "void" })).await;
    rig.clock.wait_sleep(500).await;
    rig.clock.advance(500);
    rig.settle().await;
    assert_eq!(puts.lock().unwrap().len(), 1);
    gate.open();
    wait_count(&rig.catalog_server, "/me/aura", 2).await;
    let own = rig.wait_slice::<PayProfileView>(OWN, |v| !v.saving).await;
    assert_eq!(own.aura.id, PayAuraId::Void);
    let puts = puts.lock().unwrap();
    assert_eq!(puts[0]["aura_id"], "cyber");
    assert_eq!(puts[1]["aura_id"], "void");
}

#[tokio::test]
async fn a_pending_save_is_sent_when_the_app_goes_away() {
    let puts = Arc::new(Mutex::new(Vec::new()));
    let (_dir, rig) = start(true, &puts, None).await;
    rig.call("pay.aura_pick", json!({ "id": "forest" })).await;
    let server = rig.catalog_server.clone();
    drop(rig);
    wait_count(&server, "/me/aura", 1).await;
    assert_eq!(puts.lock().unwrap()[0]["aura_id"], "forest");
}

#[tokio::test]
async fn buying_star_reloads_the_own_profile() {
    let puts = Arc::new(Mutex::new(Vec::new()));
    let (_dir, rig) = start(false, &puts, None).await;
    let own: PayProfileView = rig.slice(OWN);
    assert!(!own.has_star);
    rig.premium.store(true, Ordering::SeqCst);
    rig.call("auth.refresh_premium", json!(null)).await;
    let own = rig
        .wait_slice::<PayProfileView>(OWN, |v| v.has_star && v.aura.id == PayAuraId::Magma)
        .await;
    assert!(own.editable);
}

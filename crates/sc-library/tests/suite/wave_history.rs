use crate::common::{Script, current, loaded, ok, open, rig, track_json, urn};
use serde_json::{Value, json};

#[tokio::test]
async fn disliking_the_current_wave_track_keeps_earlier_tracks_reachable() {
    let tracks: Vec<Value> = (1..=12).map(track_json).collect();
    let ids: Vec<_> = (1..=12).collect();
    let clusters = json!({ "clusters": [
        { "id": "wave", "track_ids": ids, "tracks": tracks, "cursor": "w1" }
    ]});
    let rig = rig(Script::default().on("/recommendations", [ok(&clusters.to_string())])).await;
    rig.sign_in().await;
    open(&rig, json!({ "list": "home_wave" })).await;
    loaded(&rig, "home_wave", 12).await;
    rig.call("library.play", json!({ "key": { "list": "home_wave" } }))
        .await;
    rig.player.next();
    assert_eq!(current(&rig.player), Some(2));
    let undo = rig.library.dislike(&urn(2)).await;
    assert!(undo.done);
    assert_eq!(current(&rig.player), Some(3));
    rig.player.prev();
    assert_eq!(current(&rig.player), Some(1));
    rig.library.undo_dislike(undo);
    assert_eq!(current(&rig.player), Some(2));
}

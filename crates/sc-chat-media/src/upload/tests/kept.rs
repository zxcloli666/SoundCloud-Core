use sc_chat::{ChatError, ConversationKind, UploadState};
use serde_json::json;

use super::albums::sources;
use super::rig::Rig;

#[tokio::test(flavor = "multi_thread")]
async fn a_fatal_error_outlives_an_engine_restart_until_a_retry() {
    let mut rig = Rig::new(ConversationKind::Group);
    rig.relays();
    rig.world
        .refuse(403, json!({"error": "chat_media_star_required"}));
    let views = rig
        .uploads
        .attach(rig.conversation, None, sources(vec![rig.image(95)]))
        .await
        .unwrap();
    let id = views[0].id;
    rig.run();
    assert_eq!(rig.errors(1).await, [(id, ChatError::MediaStarRequired)]);

    let mut rig = rig.restart();
    assert!(rig.uploads.states().list().is_empty());
    rig.run();
    rig.until("the failed upload to be listed again", |rig| {
        rig.uploads.states().get(id).is_some()
    })
    .await;
    let status = rig.uploads.states().get(id).unwrap();
    assert_eq!(status.state, UploadState::Failed);
    assert_eq!(status.error, Some(ChatError::MediaStarRequired));

    rig.uploads.retry(id).await.unwrap();
    assert_eq!(rig.uploads.states().get(id).unwrap().error, None);
    let rig = rig.restart();
    assert_eq!(rig.uploads.states().get(id), None);
    assert_eq!(rig.uploads.states().list().len(), 0);
}

use std::sync::Arc;

use sc_chat::{ChatError, ConversationKind};
use sc_chat_runtime::BeforeWipe;
use uuid::Uuid;

use super::Wiper;
use crate::download::Part;
use crate::download::tests::rig::Rig as Shelf;
use crate::testing::gate::Gate;
use crate::upload::Source;
use crate::upload::tests::rig::{Path, Rig};

#[tokio::test(flavor = "multi_thread")]
async fn a_wipe_stops_work_in_flight_and_empties_the_cache() {
    let mut rig = Rig::new(ConversationKind::Group);
    let (slow, hits, _held) = rig.hanging(200);
    rig.route(vec![Path::Relay(slow)]);
    let image = Source::Path(rig.image(91).into());
    rig.uploads
        .attach(rig.conversation, None, vec![image])
        .await
        .unwrap();
    rig.run();
    rig.until("the put to start", |_| {
        hits.load(std::sync::atomic::Ordering::SeqCst) == 1
    })
    .await;
    rig.cache
        .put(Uuid::new_v4(), Part::Image, b"sealed")
        .unwrap();

    let shelf = Shelf::new();
    let media = shelf.uploaded(92);
    shelf.world.with(|state| state.hold = Some(Gate::closed()));
    let downloads = shelf.downloads.clone();
    let (conversation, attachment, id) =
        (shelf.conversation, media.attachment.clone(), media.image_id);
    let fetching = tokio::spawn(async move {
        downloads
            .fetch(conversation, id, attachment, Part::Image)
            .await
    });
    while shelf.world.gets_of(id) == 0 {
        tokio::task::yield_now().await;
    }

    let wiper = Wiper {
        uploads: Arc::downgrade(&rig.uploads),
        downloads: Arc::downgrade(&shelf.downloads),
        cache: rig.cache.clone(),
    };
    wiper.before_wipe().await;

    assert_eq!(fetching.await.unwrap(), Err(ChatError::NotReady));
    assert_eq!(rig.cache.size().unwrap(), 0);
    assert!(rig.uploads.states().list().is_empty());
    assert!(rig.upload_files().is_empty());
    assert_eq!(shelf.downloads.states().get(id), None);
    assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 1);
}

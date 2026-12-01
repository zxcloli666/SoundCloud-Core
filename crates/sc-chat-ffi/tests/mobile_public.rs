mod fake;
mod support;

use fake::{TOKEN, World};
use sc_chat::store::Store;
use sc_chat::testkit::Step;
use sc_chat::testkit::fixtures::summary;
use sc_chat::{ChatPhase, ConversationKind, KeyName};
use sc_chat_ffi::ChatKeys;
use uuid::Uuid;

const PUBLIC: Uuid = Uuid::from_u128(0x9b);
const WATCH: &str = "/chat/public/watch";

#[tokio::test]
async fn a_focused_public_chat_on_screen_is_watched_every_thirty_seconds() {
    let world = World::new(Vec::new());
    world.script_ready();
    for _ in 0..2 {
        world.server.on("POST", WATCH, Step::Empty(204, vec![]));
    }
    let phone = world.phone();
    phone.sign_in(TOKEN).await;
    phone.phases.phase(ChatPhase::Ready).await;
    let key: [u8; 32] = world
        .keys
        .load(KeyName::Database)
        .unwrap()
        .unwrap()
        .try_into()
        .unwrap();
    let mut public = summary(PUBLIC, 1);
    public.kind = ConversationKind::Public;
    Store::open(&world.dir.join("chat.db"), &key)
        .unwrap()
        .put_conversations(&[public])
        .unwrap();

    phone.client.set_visible(true);
    phone.client.set_focus(Some(PUBLIC));
    world.clock.napping("the refresh", |ms| ms == 30_000).await;
    assert_eq!(world.calls("POST", WATCH), 1);

    world.clock.pass("the refresh", |ms| ms == 30_000).await;
    world
        .clock
        .napping("the next refresh", |ms| ms == 30_000)
        .await;
    assert_eq!(world.calls("POST", WATCH), 2);
}

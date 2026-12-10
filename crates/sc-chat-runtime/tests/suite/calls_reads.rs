use crate::support;

use sc_chat::testkit::Step;
use sc_chat::testkit::fixtures::summary;
use sc_chat::{
    ChatError, ConversationKind, EmbedsQuery, HistoryQuery, ListFilter, ListQuery, RichText,
    SearchQuery,
};
use sc_chat_runtime::{EMBEDS_DEFAULT, EMBEDS_MAX, HISTORY_MAX, LIST_MAX, OPEN_PAGE, SEARCH_MAX};
use support::{Kit, post, post_with_track};
use uuid::Uuid;

const CHAT: Uuid = Uuid::from_u128(0xc);

fn rich(text: &str) -> RichText {
    RichText {
        text: text.into(),
        spans: Vec::new(),
    }
}

fn listing(limit: u32) -> ListQuery {
    ListQuery {
        filter: ListFilter::All,
        cursor: None,
        limit,
    }
}

fn history(before: Option<i64>, after: Option<i64>, limit: u32) -> HistoryQuery {
    HistoryQuery {
        before,
        after,
        limit,
    }
}

#[tokio::test]
async fn every_read_waits_for_the_store() {
    let kit = Kit::new();
    let runtime = kit.start();

    assert_eq!(
        runtime.conversations(listing(10)).await.err(),
        Some(ChatError::NotReady)
    );
    assert_eq!(runtime.open(CHAT).await.err(), Some(ChatError::NotReady));
    assert_eq!(
        runtime.history(CHAT, history(None, None, 5)).await.err(),
        Some(ChatError::NotReady)
    );
    assert_eq!(
        runtime.save_draft(CHAT, None).await.err(),
        Some(ChatError::NotReady)
    );
}

#[tokio::test]
async fn the_conversation_list_is_capped_at_two_hundred_and_floored_at_one() {
    let kit = Kit::signed_in();
    let runtime = kit.ready().await;
    let items: Vec<_> = (1..=LIST_MAX as u128 + 5)
        .map(|n| summary(Uuid::from_u128(n), 1))
        .collect();
    runtime
        .core()
        .unwrap()
        .store
        .put_conversations(&items)
        .unwrap();

    let capped = runtime.conversations(listing(u32::MAX)).await.unwrap();
    let floored = runtime.conversations(listing(0)).await.unwrap();
    let some = runtime.conversations(listing(7)).await.unwrap();

    assert_eq!(capped.items.len(), LIST_MAX as usize);
    assert!(capped.next_cursor.is_some());
    assert_eq!(floored.items.len(), 1);
    assert_eq!(some.items.len(), 7);
}

#[tokio::test]
async fn history_is_capped_and_asks_the_server_only_past_the_local_end() {
    let kit = Kit::signed_in();
    let runtime = kit.ready().await;
    let store = runtime.core().unwrap().store.clone();
    store.put_conversations(&[summary(CHAT, 300)]).unwrap();
    let rows: Vec<_> = (2..=HISTORY_MAX as i64 + 10)
        .map(|seq| post(CHAT, seq, "hello"))
        .collect();
    store.put_messages(&rows).unwrap();
    let path = format!("/chat/conversations/{CHAT}/messages");

    let capped = runtime
        .history(CHAT, history(None, None, u32::MAX))
        .await
        .unwrap();
    assert_eq!(capped.messages.len(), HISTORY_MAX as usize);
    assert!(capped.more);
    let floored = runtime.history(CHAT, history(None, None, 0)).await.unwrap();
    assert_eq!(floored.messages.len(), 1);
    assert_eq!(kit.calls("GET", &path), 0);

    kit.server.on("GET", &path, Step::Fail(ChatError::Offline));
    let older = runtime
        .history(CHAT, history(Some(4), None, 50))
        .await
        .unwrap();
    assert_eq!(older.messages.len(), 2);
    assert_eq!(kit.calls("GET", &path), 1);

    store.put_messages(&[post(CHAT, 1, "hello")]).unwrap();
    let first = runtime
        .history(CHAT, history(Some(4), None, 50))
        .await
        .unwrap();
    assert_eq!(first.messages.len(), 3);
    assert!(!first.more);
    assert_eq!(kit.calls("GET", &path), 1);

    let newer = runtime
        .history(CHAT, history(None, Some(HISTORY_MAX as i64 + 9), 50))
        .await
        .unwrap();
    assert_eq!(newer.messages.len(), 1);
    assert_eq!(kit.calls("GET", &path), 1);
}

#[tokio::test]
async fn an_opened_thread_has_one_page_its_pending_posts_and_its_draft() {
    let kit = Kit::signed_in();
    let runtime = kit.ready().await;
    let store = runtime.core().unwrap().store.clone();
    store.put_conversations(&[summary(CHAT, 120)]).unwrap();
    let rows: Vec<_> = (1..=120).map(|seq| post(CHAT, seq, "hello")).collect();
    store.put_messages(&rows).unwrap();
    runtime
        .save_draft(CHAT, Some(rich("half a thought")))
        .await
        .unwrap();

    let opened = runtime.open(CHAT).await.unwrap();

    assert_eq!(opened.messages.len(), OPEN_PAGE as usize);
    assert!(opened.more_before);
    assert_eq!(opened.conversation.id, CHAT);
    assert_eq!(opened.draft, Some(rich("half a thought")));
    assert!(opened.typing.is_empty());
    assert_eq!(
        runtime.open(Uuid::from_u128(0x404)).await.err(),
        Some(ChatError::NotFound)
    );
}

#[tokio::test]
async fn a_blank_draft_clears_the_saved_one() {
    let kit = Kit::signed_in();
    let runtime = kit.ready().await;
    let store = runtime.core().unwrap().store.clone();
    store.put_conversations(&[summary(CHAT, 1)]).unwrap();

    runtime.save_draft(CHAT, Some(rich("text"))).await.unwrap();
    assert_eq!(store.draft(CHAT).unwrap(), Some(rich("text")));
    runtime.save_draft(CHAT, Some(rich("  \n"))).await.unwrap();
    assert_eq!(store.draft(CHAT).unwrap(), None);
}

#[tokio::test]
async fn search_is_capped_and_a_blank_query_finds_nothing() {
    let kit = Kit::signed_in();
    let runtime = kit.ready().await;
    let store = runtime.core().unwrap().store.clone();
    store.put_conversations(&[summary(CHAT, 150)]).unwrap();
    let rows: Vec<_> = (1..=150)
        .map(|seq| post(CHAT, seq, "hello there"))
        .collect();
    store.put_messages(&rows).unwrap();
    let query = |text: &str, limit| SearchQuery {
        text: text.into(),
        conversation_id: None,
        limit,
    };

    let capped = runtime.search(query("hello", u32::MAX)).await.unwrap();
    let floored = runtime.search(query("hello", 0)).await.unwrap();
    let blank = runtime.search(query("   ", 10)).await.unwrap();

    assert_eq!(capped.len(), SEARCH_MAX as usize);
    assert_eq!(floored.len(), 1);
    assert!(blank.is_empty());
}

#[tokio::test]
async fn the_link_page_is_capped_at_one_hundred() {
    let kit = Kit::signed_in();
    let runtime = kit.ready().await;
    let store = runtime.core().unwrap().store.clone();
    store.put_conversations(&[summary(CHAT, 130)]).unwrap();
    let rows: Vec<_> = (1..=130)
        .map(|seq| post_with_track(CHAT, seq, "listen"))
        .collect();
    store.put_messages(&rows).unwrap();
    let query = |limit| EmbedsQuery {
        kinds: Vec::new(),
        before: None,
        before_position: None,
        limit,
    };

    let capped = runtime.embeds(CHAT, query(u32::MAX)).await.unwrap();
    let defaulted = runtime.embeds(CHAT, query(0)).await.unwrap();

    assert_eq!(capped.items.len(), EMBEDS_MAX as usize);
    assert_eq!(defaulted.items.len(), EMBEDS_DEFAULT as usize);
}

#[tokio::test]
async fn the_picture_page_is_capped_like_history() {
    let kit = Kit::signed_in();
    let runtime = kit.ready().await;
    let store = runtime.core().unwrap().store.clone();
    let mut direct = summary(CHAT, 1);
    direct.kind = ConversationKind::Direct;
    store.put_conversations(&[direct]).unwrap();

    let page = runtime.images_before(CHAT, None, u32::MAX).await.unwrap();

    assert!(page.messages.is_empty());
    assert!(!page.more);
}

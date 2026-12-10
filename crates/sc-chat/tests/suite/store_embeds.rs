use crate::store_support;

use sc_chat::{EmbedKind, EmbedsQuery};
use store_support::{PEER, conv, post_with_embeds, post_with_track, store, track};

#[test]
fn embeds_page_by_kind_and_seq() {
    let store = store();
    let id = conv();
    store
        .put_messages(&[
            post_with_track(id, 1, "раз", "One"),
            post_with_track(id, 2, "два", "Two"),
            post_with_track(id, 3, "три", "Three"),
        ])
        .unwrap();
    let query = |before, limit| EmbedsQuery {
        kinds: vec![EmbedKind::Track],
        before,
        before_position: None,
        limit,
    };
    let first = store.embeds(id, &query(None, 2)).unwrap();
    let titles: Vec<_> = first
        .items
        .iter()
        .map(|hit| hit.embed.title.as_str())
        .collect();
    assert_eq!(titles, vec!["Three", "Two"]);
    assert!(first.more);
    let rest = store.embeds(id, &query(Some(2), 2)).unwrap();
    assert_eq!(rest.items[0].embed.title, "One");
    assert_eq!(rest.items[0].sender, PEER);
    assert!(!rest.more);
    let playlists = EmbedsQuery {
        kinds: vec![EmbedKind::Playlist],
        before: None,
        before_position: None,
        limit: 5,
    };
    assert!(store.embeds(id, &playlists).unwrap().items.is_empty());
}

#[test]
fn embeds_cursor_keeps_remaining_positions_of_a_boundary_message() {
    let store = store();
    let id = conv();
    let mut user = track("User 1");
    user.kind = sc_chat::sc_chat_wire::proto::EmbedKind::User as i32;
    let multi = post_with_embeds(
        id,
        5,
        "много",
        vec![track("Track 0"), user, track("Track 2")],
    );
    store
        .put_messages(&[post_with_track(id, 4, "раньше", "Earlier"), multi])
        .unwrap();

    let first = store
        .embeds(
            id,
            &EmbedsQuery {
                kinds: vec![EmbedKind::Track],
                before: None,
                before_position: None,
                limit: 1,
            },
        )
        .unwrap();
    assert!(first.more);
    assert_eq!(first.items.len(), 1);
    assert_eq!(
        (
            first.items[0].seq,
            first.items[0].position,
            first.items[0].embed.title.as_str()
        ),
        (5, 0, "Track 0")
    );

    let last = first.items.last().unwrap();
    let second = store
        .embeds(
            id,
            &EmbedsQuery {
                kinds: vec![EmbedKind::Track],
                before: Some(last.seq),
                before_position: Some(last.position),
                limit: 2,
            },
        )
        .unwrap();
    assert!(!second.more);
    let rest: Vec<_> = second
        .items
        .iter()
        .map(|hit| (hit.seq, hit.position, hit.embed.title.as_str()))
        .collect();
    assert_eq!(rest, vec![(5, 2, "Track 2"), (4, 0, "Earlier")]);
}

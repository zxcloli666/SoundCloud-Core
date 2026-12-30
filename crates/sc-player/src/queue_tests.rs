use std::sync::Arc;

use crate::fixtures::{ids, list, queue_of, track, urn};
use crate::queue::Queue;
use crate::types::QueueOrigin;

fn sorted(mut ids: Vec<i64>) -> Vec<i64> {
    ids.sort();
    ids
}

#[test]
fn play_from_a_list_points_at_the_track() {
    let mut queue = Queue::default();
    let current = queue.start(Arc::new(track(3)), list(1..=5));
    assert_eq!(current.id, 3);
    assert_eq!(ids(&queue.tracks), vec![1, 2, 3, 4, 5]);
    assert_eq!(queue.index, Some(2));
    assert!(queue.original.is_none());
}

#[test]
fn a_track_missing_from_its_list_goes_first() {
    let mut queue = Queue::default();
    let current = queue.start(Arc::new(track(9)), list(1..=3));
    assert_eq!(current.id, 9);
    assert_eq!(ids(&queue.tracks), vec![9, 1, 2, 3]);
    assert_eq!(queue.index, Some(0));
}

#[test]
fn play_with_shuffle_keeps_the_track_first_and_every_track_once() {
    fastrand::seed(7);
    let mut queue = Queue {
        shuffle: true,
        ..Queue::default()
    };
    let current = queue.start(Arc::new(track(5)), list(1..=20));
    assert_eq!(current.id, 5);
    assert_eq!(queue.index, Some(0));
    assert_eq!(queue.tracks[0].id, 5);
    assert_eq!(sorted(ids(&queue.tracks)), (1..=20).collect::<Vec<_>>());
    assert_eq!(
        ids(queue.original.as_ref().unwrap()),
        (1..=20).collect::<Vec<_>>()
    );
}

#[test]
fn shelf_shuffle_only_changes_tracks_to_the_right_of_the_clicked_card() {
    let mut queue = Queue {
        shuffle: true,
        ..Queue::default()
    };
    for at in [1, 3, 5] {
        let current = queue.start_shelf(Arc::new(track(at)), list(1..=5));
        assert_eq!(current.id, at);
        assert_eq!(queue.remaining(), (5 - at) as usize);
        assert_eq!(
            ids(&queue.tracks[..at as usize]),
            (1..=at).collect::<Vec<_>>()
        );
        assert_eq!(
            sorted(ids(&queue.tracks[at as usize..])),
            (at + 1..=5).collect::<Vec<_>>()
        );
    }
    assert!(queue.forward(false, &|_| false).0.is_none());
    queue.toggle_shuffle(Some(&urn(5)));
    assert_eq!(ids(&queue.tracks), vec![1, 2, 3, 4, 5]);
    assert_eq!(queue.index, Some(4));
}

#[test]
fn shuffle_keeps_the_played_part_and_off_restores_the_order() {
    fastrand::seed(11);
    let mut queue = queue_of(1..=30, 4);
    queue.toggle_shuffle(Some(&urn(5)));
    assert!(queue.shuffle);
    assert_eq!(ids(&queue.tracks[..5]), vec![1, 2, 3, 4, 5]);
    assert_eq!(
        sorted(ids(&queue.tracks[5..])),
        (6..=30).collect::<Vec<_>>()
    );
    assert_ne!(ids(&queue.tracks[5..]), (6..=30).collect::<Vec<_>>());
    queue.index = Some(12);
    let playing = queue.tracks[12].id;
    queue.toggle_shuffle(Some(&urn(playing)));
    assert!(!queue.shuffle);
    assert_eq!(ids(&queue.tracks), (1..=30).collect::<Vec<_>>());
    assert_eq!(queue.index, Some(playing as usize - 1));
    assert!(queue.original.is_none());
}

#[test]
fn shuffle_off_without_a_track_only_drops_the_flag() {
    let mut queue = queue_of(1..=5, 0);
    queue.toggle_shuffle(None);
    let shuffled = ids(&queue.tracks);
    queue.toggle_shuffle(None);
    assert!(!queue.shuffle);
    assert!(queue.original.is_none());
    assert_eq!(ids(&queue.tracks), shuffled);
}

#[test]
fn added_tracks_under_shuffle_land_after_the_current_one() {
    fastrand::seed(3);
    let mut queue = queue_of(1..=5, 2);
    queue.toggle_shuffle(Some(&urn(3)));
    queue.add(list(10..=19), Some(QueueOrigin::Auto));
    assert_eq!(ids(&queue.tracks[..3]), vec![1, 2, 3]);
    assert_eq!(queue.tracks.len(), 15);
    assert_eq!(queue.origins.get(&urn(12)), Some(&QueueOrigin::Auto));
    let original = ids(queue.original.as_ref().unwrap());
    assert_eq!(&original[5..], &(10..=19).collect::<Vec<_>>()[..]);
}

#[test]
fn added_tracks_under_shuffle_stay_behind_play_next() {
    fastrand::seed(5);
    let mut queue = queue_of(1..=5, 0);
    queue.toggle_shuffle(Some(&urn(1)));
    queue.add_next(list([10, 11]));
    queue.add(list(20..=29), None);
    assert_eq!(ids(&queue.tracks[..3]), vec![1, 10, 11]);
    queue.add_next(list([12]));
    assert_eq!(ids(&queue.tracks[..4]), vec![1, 10, 11, 12]);
}

#[test]
fn add_without_shuffle_appends_and_keeps_origins_optional() {
    let mut queue = queue_of(1..=3, 0);
    queue.add(list([7, 8]), None);
    assert_eq!(ids(&queue.tracks), vec![1, 2, 3, 7, 8]);
    assert!(queue.origins.is_empty());
}

#[test]
fn play_next_stacks_in_the_order_it_was_asked() {
    let mut queue = queue_of(1..=5, 1);
    queue.add_next(list([10]));
    queue.add_next(list([11]));
    queue.add_next(list([12, 13]));
    assert_eq!(ids(&queue.tracks), vec![1, 2, 10, 11, 12, 13, 3, 4, 5]);
    assert_eq!(queue.queued_next(), 4);
    assert_eq!(queue.origins.get(&urn(13)), Some(&QueueOrigin::Added));
}

#[test]
fn play_next_counts_down_as_its_tracks_are_played() {
    let mut queue = queue_of(1..=5, 1);
    queue.add_next(list([10, 11]));
    queue.jump(2);
    assert_eq!(queue.queued_next(), 1);
    queue.add_next(list([12]));
    assert_eq!(ids(&queue.tracks), vec![1, 2, 10, 11, 12, 3, 4, 5]);
}

#[test]
fn play_next_survives_tracks_appended_at_the_end() {
    let mut queue = queue_of(1..=3, 0);
    queue.add_next(list([10]));
    queue.add(list([20, 21]), Some(QueueOrigin::Auto));
    queue.add_end(list([30]));
    queue.add_next(list([11]));
    assert_eq!(ids(&queue.tracks), vec![1, 10, 11, 2, 3, 20, 21, 30]);
}

#[test]
fn play_next_starts_over_after_a_reorder() {
    let mut queue = queue_of(1..=4, 0);
    queue.add_next(list([10]));
    queue.move_track(3, 4);
    queue.add_next(list([11]));
    assert_eq!(queue.tracks[1].id, 11);
}

#[test]
fn play_next_into_an_empty_queue_goes_first() {
    let mut queue = Queue::default();
    queue.add_next(list([1, 2]));
    assert_eq!(ids(&queue.tracks), vec![1, 2]);
    assert_eq!(queue.index, None);
}

#[test]
fn removing_around_the_current_track_keeps_it_current() {
    let mut queue = queue_of(1..=6, 3);
    assert!(queue.remove(1));
    assert_eq!(queue.index, Some(2));
    assert_eq!(queue.tracks[2].id, 4);
    assert!(queue.remove(4));
    assert_eq!(queue.index, Some(2));
    assert!(!queue.remove(10));
    assert_eq!(ids(&queue.tracks), vec![1, 3, 4, 5]);
}

#[test]
fn removing_the_current_track_leaves_its_follower_next() {
    let mut queue = queue_of(1..=4, 1);
    queue.remove(1);
    assert!(queue.detached);
    assert_eq!(queue.index, Some(1));
    let (next, _) = queue.forward(false, &|_| false);
    assert_eq!(next.map(|at| queue.tracks[at].id), Some(3));
    let (back, _) = queue.backward(&|_| false);
    assert_eq!(back.map(|at| queue.tracks[at].id), Some(1));
}

#[test]
fn removing_the_last_current_track_ends_the_queue() {
    let mut queue = queue_of(1..=3, 2);
    queue.remove(2);
    assert_eq!(queue.index, Some(2));
    assert!(queue.detached);
    assert_eq!(queue.forward(false, &|_| false).0, None);
    queue.remove(0);
    queue.remove(0);
    assert_eq!(queue.index, None);
    assert!(!queue.detached);
}

#[test]
fn removing_drops_the_track_from_the_original_order() {
    let mut queue = queue_of(1..=4, 0);
    queue.toggle_shuffle(Some(&urn(1)));
    let at = queue.tracks.iter().position(|track| track.id == 3).unwrap();
    queue.remove(at);
    assert_eq!(ids(queue.original.as_ref().unwrap()), vec![1, 2, 4]);
}

#[test]
fn moving_tracks_follows_the_current_one() {
    let cases = [
        (2, 0, 2, 0),
        (0, 4, 2, 1),
        (4, 0, 2, 3),
        (3, 4, 2, 2),
        (0, 1, 2, 2),
    ];
    for (from, to, index, expected) in cases {
        let mut queue = queue_of(1..=5, index);
        let current = queue.tracks[index].id;
        assert!(queue.move_track(from, to));
        assert_eq!(queue.index, Some(expected), "{from} -> {to}");
        assert_eq!(queue.tracks[expected].id, current);
    }
}

#[test]
fn moving_out_of_range_changes_nothing() {
    let mut queue = queue_of(1..=3, 1);
    assert!(!queue.move_track(5, 0));
    assert!(!queue.move_track(0, 3));
    assert!(!queue.move_track(1, 1));
    assert_eq!(ids(&queue.tracks), vec![1, 2, 3]);
}

#[test]
fn clear_and_undo_bring_the_queue_back() {
    let mut queue = queue_of(1..=5, 2);
    queue.add(list([6]), Some(QueueOrigin::Auto));
    let cleared = queue.clear(Some(&urn(3))).unwrap();
    assert!(queue.tracks.is_empty());
    assert_eq!(queue.index, None);
    assert!(queue.origins.is_empty());
    queue.restore(cleared, Some(&urn(3)));
    assert_eq!(ids(&queue.tracks), vec![1, 2, 3, 4, 5, 6]);
    assert_eq!(queue.index, Some(2));
    assert_eq!(queue.origins.get(&urn(6)), Some(&QueueOrigin::Auto));
}

#[test]
fn undo_after_another_track_started_points_at_it() {
    let mut queue = queue_of(1..=5, 2);
    let cleared = queue.clear(Some(&urn(3))).unwrap();
    queue.restore(cleared, Some(&urn(5)));
    assert_eq!(queue.index, Some(4));
    let mut queue = queue_of(1..=5, 2);
    let cleared = queue.clear(Some(&urn(3))).unwrap();
    queue.restore(cleared, Some(&urn(42)));
    assert_eq!(queue.index, None);
}

#[test]
fn clearing_an_empty_queue_has_nothing_to_undo() {
    let mut queue = Queue::default();
    assert!(queue.clear(None).is_none());
}

#[test]
fn forward_skips_and_stops_at_the_end_or_wraps() {
    let queue = queue_of(1..=5, 1);
    let skip = |track: &sc_model::Track| track.id == 3 || track.id == 4;
    let (found, skipped) = queue.forward(false, &skip);
    assert_eq!(found, Some(4));
    assert_eq!(ids(&skipped), vec![3, 4]);
    let queue = queue_of(1..=5, 4);
    assert_eq!(queue.forward(false, &skip).0, None);
    assert_eq!(queue.forward(true, &skip).0, Some(0));
}

#[test]
fn repeat_all_on_a_single_track_comes_back_to_it() {
    let queue = queue_of([1], 0);
    assert_eq!(queue.forward(true, &|_| false).0, Some(0));
    assert_eq!(queue.forward(false, &|_| false).0, None);
}

#[test]
fn a_queue_of_skipped_tracks_has_no_next_even_with_wrap() {
    let queue = queue_of(1..=3, 0);
    let (found, skipped) = queue.forward(true, &|_| true);
    assert_eq!(found, None);
    assert_eq!(skipped.len(), 3);
}

#[test]
fn backward_skips_and_stops_at_the_start() {
    let queue = queue_of(1..=5, 3);
    let (found, skipped) = queue.backward(&|track| track.id == 3);
    assert_eq!(found, Some(1));
    assert_eq!(ids(&skipped), vec![3]);
    let queue = queue_of(1..=5, 0);
    assert_eq!(queue.backward(&|_| false).0, None);
}

#[test]
fn a_new_list_keeps_the_current_track_or_forgets_the_index() {
    let mut queue = queue_of(1..=5, 2);
    queue.set(list([7, 3, 9]), Some(&urn(3)));
    assert_eq!(queue.index, Some(1));
    queue.set(list([7, 9]), Some(&urn(3)));
    assert_eq!(queue.index, None);
    assert_eq!(queue.forward(false, &|_| false).0, Some(0));
}

#[test]
fn a_new_list_under_shuffle_puts_the_current_track_first() {
    fastrand::seed(5);
    let mut queue = Queue {
        shuffle: true,
        ..queue_of(1..=3, 0)
    };
    queue.set(list(1..=10), Some(&urn(4)));
    assert_eq!(queue.index, Some(0));
    assert_eq!(queue.tracks[0].id, 4);
    assert_eq!(
        ids(queue.original.as_ref().unwrap()),
        (1..=10).collect::<Vec<_>>()
    );
}

#[test]
fn origins_are_set_cleared_and_reset_by_a_new_play() {
    let mut queue = queue_of(1..=3, 0);
    assert!(queue.set_origin(&urn(2), Some(QueueOrigin::Added)));
    assert!(!queue.set_origin(&urn(2), Some(QueueOrigin::Added)));
    assert!(queue.set_origin(&urn(2), None));
    queue.add_end(list([4]));
    assert_eq!(queue.origins.get(&urn(4)), Some(&QueueOrigin::Added));
    queue.start(Arc::new(track(1)), list(1..=2));
    assert!(queue.origins.is_empty());
}

#[test]
fn playing_a_lone_track_under_shuffle_keeps_it_in_the_original_order() {
    let mut queue = queue_of(1..=3, 0);
    queue.toggle_shuffle(Some(&urn(1)));
    queue.append_and_jump(Arc::new(track(9)));
    queue.toggle_shuffle(Some(&urn(9)));
    assert_eq!(ids(&queue.tracks), vec![1, 2, 3, 9]);
    assert_eq!(queue.index, Some(3));
}

#[test]
fn moving_upcoming_tracks_keeps_the_detached_boundary() {
    let mut queue = queue_of(1..=4, 1);
    queue.remove(1);
    for (from, to, next) in [(2, 1, 4), (1, 2, 3)] {
        assert!(queue.move_track(from, to));
        assert_eq!(queue.index, Some(1));
        let (at, _) = queue.forward(false, &|_| false);
        assert_eq!(at.map(|i| queue.tracks[i].id), Some(next));
    }
}

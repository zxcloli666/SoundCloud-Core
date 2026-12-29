use super::Song;
use sc_model::Track;
use std::collections::{HashSet, VecDeque};
use std::sync::Arc;

pub(super) fn arrange(
    mut pool: Vec<(Track, Song, i32)>,
    exclude: &[Arc<Track>],
    artist_station: bool,
) -> Vec<Track> {
    let mut ids = HashSet::new();
    let mut works = HashSet::new();
    let mut recordings = HashSet::new();
    let mut recent = VecDeque::new();
    let split = exclude.len().saturating_sub(160);
    for track in &exclude[..split] {
        ids.insert(sc_model::canonical_track_urn(&track.urn).unwrap_or_else(|| track.urn.clone()));
    }
    for track in &exclude[split..] {
        let song = Song::new(track);
        ids.insert(song.id.clone());
        works.insert(song.work.clone());
        recordings.extend(song.isrc.clone());
        recent.push_front(song);
        recent.truncate(10);
    }
    let originals: HashSet<_> = pool
        .iter()
        .filter(|(_, s, _)| {
            !s.version
                && !ids.contains(&s.id)
                && s.isrc.as_ref().is_none_or(|id| !recordings.contains(id))
        })
        .map(|(_, s, _)| s.work.clone())
        .collect();
    let mut out = Vec::new();
    while !pool.is_empty() {
        let mut best = None;
        let mut fallback = None;
        for (i, (_, song, score)) in pool.iter().enumerate() {
            if ids.contains(&song.id)
                || works.contains(&song.work)
                || song.isrc.as_ref().is_some_and(|id| recordings.contains(id))
            {
                continue;
            }
            let artist = recent
                .iter()
                .filter(|old| old.artist == song.artist)
                .count();
            let crowded = !artist_station
                && (artist >= 2 || recent.iter().take(3).any(|old| old.artist == song.artist));
            let mut value = *score;
            for old in recent.iter().take(5) {
                if song.genre.is_some() && old.genre == song.genre {
                    value -= 2;
                }
                if song.tag.is_some() && old.tag == song.tag {
                    value -= 3;
                }
                if old.artist == song.artist {
                    value -= 5;
                }
            }
            if song.version && originals.contains(&song.work) {
                continue;
            }
            let slot = if crowded { &mut fallback } else { &mut best };
            if slot.is_none_or(|(_, s)| value > s) {
                *slot = Some((i, value));
            }
        }
        let Some((i, _)) = best.or(fallback) else {
            break;
        };
        let (track, song, _) = pool.remove(i);
        ids.insert(song.id.clone());
        works.insert(song.work.clone());
        recordings.extend(song.isrc.clone());
        recent.push_front(song);
        recent.truncate(10);
        out.push(track);
    }
    out
}

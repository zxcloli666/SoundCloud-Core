use std::collections::{HashMap, HashSet};

use sc_api::{ApiError, Call};
use sc_model::Track;
use serde::Deserialize;
use tokio::task::JoinSet;

use crate::discovery::genre::genre_color;
use crate::discovery::tracks_of;
use crate::fetch::Page;
use crate::library::Library;
use crate::pages::{GenreShelf, PageData};

const LIKED: usize = 100;
const SEEDS: usize = 30;
const RELATED: usize = 20;
const RECOMMENDED: usize = 40;
const SHELVES: usize = 7;
const SHELF_MIN: usize = 4;
pub const TERRITORY_CAP: usize = 24;

#[derive(Deserialize, Default)]
#[serde(default)]
struct Liked {
    collection: Vec<Track>,
}

struct Pooled {
    count: usize,
    first: usize,
    track: Track,
}

impl Library {
    pub(super) async fn feed_page(&self) -> Result<Page, ApiError> {
        let call = Call::get("/me/likes/tracks")
            .query("limit", LIKED)
            .query("page", 0);
        let liked = self.0.api.call::<Liked>(call).await?.collection;
        let mut tasks = JoinSet::new();
        for urn in sample(&liked, SEEDS) {
            let player = self.0.player.clone();
            tasks.spawn(async move { player.related(&urn, RELATED).await });
        }
        let liked_urns: HashSet<&str> = liked.iter().map(|track| track.urn.as_str()).collect();
        let mut pool: HashMap<String, Pooled> = HashMap::new();
        let mut failure = None;
        let mut answers = 0;
        while let Some(joined) = tasks.join_next().await {
            let Ok(answer) = joined else {
                continue;
            };
            let tracks = match answer {
                Ok(tracks) => tracks,
                Err(error) => {
                    failure.get_or_insert(error);
                    continue;
                }
            };
            answers += 1;
            for track in tracks {
                if liked_urns.contains(track.urn.as_str()) {
                    continue;
                }
                let first = pool.len();
                pool.entry(track.urn.clone())
                    .and_modify(|entry| entry.count += 1)
                    .or_insert(Pooled {
                        count: 1,
                        first,
                        track,
                    });
            }
        }
        if let (0, Some(error)) = (answers, failure) {
            return Err(error);
        }
        let mut ranked: Vec<Pooled> = pool.into_values().collect();
        ranked.sort_by_key(|entry| (std::cmp::Reverse(entry.count), entry.first));
        let genres = shelves(&liked, &ranked);
        for entry in &ranked {
            self.0.entities.put_track(&entry.track);
        }
        let recommended = ranked
            .into_iter()
            .take(RECOMMENDED)
            .map(|entry| entry.track)
            .collect();
        Ok(Page::of(
            tracks_of(recommended),
            None,
            Some(PageData::Feed { genres }),
        ))
    }
}

fn shelves(liked: &[Track], ranked: &[Pooled]) -> Vec<GenreShelf> {
    let mut counts: HashMap<String, (usize, usize)> = HashMap::new();
    for (at, track) in liked.iter().enumerate() {
        if let Some(genre) = genre_of(track) {
            counts.entry(genre).or_insert((0, at)).0 += 1;
        }
    }
    let mut ranking: Vec<(String, (usize, usize))> = counts.into_iter().collect();
    ranking.sort_by_key(|(_, (count, first))| (std::cmp::Reverse(*count), *first));
    let picked: Vec<(String, usize, Vec<String>)> = ranking
        .into_iter()
        .filter_map(|(genre, (count, _))| {
            let tracks: Vec<String> = ranked
                .iter()
                .filter(|entry| genre_of(&entry.track).as_deref() == Some(genre.as_str()))
                .map(|entry| entry.track.urn.clone())
                .collect();
            (tracks.len() >= SHELF_MIN).then_some((genre, count.max(1), tracks))
        })
        .take(SHELVES)
        .collect();
    let total: usize = picked
        .iter()
        .map(|(_, count, _)| *count)
        .sum::<usize>()
        .max(1);
    picked
        .into_iter()
        .map(|(genre, count, tracks)| GenreShelf {
            share: count as f64 / total as f64,
            color: genre_color(&genre).unwrap_or_default(),
            genre,
            tracks,
        })
        .collect()
}

fn genre_of(track: &Track) -> Option<String> {
    let genre = track.genre.as_deref()?.trim().to_lowercase();
    (!genre.is_empty()).then_some(genre)
}

fn sample(tracks: &[Track], limit: usize) -> Vec<String> {
    let mut picked: Vec<&Track> = tracks.iter().take(limit).collect();
    for (at, track) in tracks.iter().enumerate().skip(limit) {
        let swap = fastrand::usize(..=at);
        if swap < limit {
            picked[swap] = track;
        }
    }
    picked.into_iter().map(|track| track.urn.clone()).collect()
}

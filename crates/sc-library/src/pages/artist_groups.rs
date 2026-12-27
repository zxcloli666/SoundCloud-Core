use std::cmp::Ordering;
use std::collections::BTreeMap;

use sc_model::Track;

use crate::pages::artist::ArtistAlbum;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YearTracks {
    pub year: Option<u32>,
    pub urns: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YearAlbums {
    pub year: Option<u32>,
    pub albums: Vec<ArtistAlbum>,
}

pub fn group_tracks_by_year(tracks: &[Track]) -> Vec<YearTracks> {
    let mut by_year: BTreeMap<u32, Vec<&Track>> = BTreeMap::new();
    let mut undated: Vec<&Track> = Vec::new();
    for track in tracks {
        let year = track
            .enrichment
            .as_ref()
            .and_then(|e| e.release_year)
            .filter(|&y| y > 1900);
        match year {
            Some(y) => by_year.entry(y).or_default().push(track),
            None => undated.push(track),
        }
    }
    let mut out = Vec::with_capacity(by_year.len() + usize::from(!undated.is_empty()));
    for (year, mut items) in by_year.into_iter().rev() {
        items.sort_by(|a, b| compare_release_date_desc(a, b));
        out.push(YearTracks {
            year: Some(year),
            urns: items.into_iter().map(|t| t.urn.clone()).collect(),
        });
    }
    if !undated.is_empty() {
        undated.sort_by(|a, b| compare_release_date_desc(a, b));
        out.push(YearTracks {
            year: None,
            urns: undated.into_iter().map(|t| t.urn.clone()).collect(),
        });
    }
    out
}

pub fn group_albums_by_year(albums: &[ArtistAlbum]) -> Vec<YearAlbums> {
    let mut by_year: BTreeMap<u32, Vec<ArtistAlbum>> = BTreeMap::new();
    let mut undated: Vec<ArtistAlbum> = Vec::new();
    for album in albums {
        match album.release_year.filter(|&y| y > 1900) {
            Some(y) => by_year.entry(y).or_default().push(album.clone()),
            None => undated.push(album.clone()),
        }
    }
    let mut out = Vec::with_capacity(by_year.len() + usize::from(!undated.is_empty()));
    for (year, items) in by_year.into_iter().rev() {
        out.push(YearAlbums {
            year: Some(year),
            albums: items,
        });
    }
    if !undated.is_empty() {
        out.push(YearAlbums {
            year: None,
            albums: undated,
        });
    }
    out
}

fn compare_release_date_desc(a: &Track, b: &Track) -> Ordering {
    let da = a
        .enrichment
        .as_ref()
        .and_then(|e| e.release_date.as_deref());
    let db = b
        .enrichment
        .as_ref()
        .and_then(|e| e.release_date.as_deref());
    match (da, db) {
        (Some(da), Some(db)) => db.cmp(da),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn track(id: u64, year: Option<u32>, date: Option<&str>) -> Track {
        serde_json::from_value(json!({
            "id": id,
            "urn": format!("soundcloud:tracks:{id}"),
            "title": format!("Track {id}"),
            "duration": 180_000,
            "user": { "id": 1, "urn": "soundcloud:users:1", "username": "Artist" },
            "enrichment": {
                "release_year": year,
                "release_date": date,
            }
        }))
        .unwrap()
    }

    fn album(id: &str, year: Option<u32>) -> ArtistAlbum {
        ArtistAlbum {
            id: id.into(),
            album_id: Some(id.into()),
            sc_playlist_urn: None,
            title: id.into(),
            kind: "album".into(),
            release_year: year,
            release_date: None,
            cover_url: None,
            role: "primary".into(),
            available_track_count: None,
            total_track_count: None,
        }
    }

    #[test]
    fn groups_tracks_descending_by_year_and_release_date() {
        let items = vec![
            track(1, Some(2020), Some("2020-03-01")),
            track(2, None, None),
            track(3, Some(2024), Some("2024-01-10")),
            track(4, Some(2024), Some("2024-09-22")),
            track(5, Some(2024), None),
        ];
        let buckets = group_tracks_by_year(&items);
        assert_eq!(buckets.len(), 3);
        assert_eq!(buckets[0].year, Some(2024));
        assert_eq!(
            buckets[0].urns,
            vec![
                "soundcloud:tracks:4",
                "soundcloud:tracks:3",
                "soundcloud:tracks:5"
            ]
        );
        assert_eq!(buckets[1].year, Some(2020));
        assert_eq!(buckets[1].urns, vec!["soundcloud:tracks:1"]);
        assert_eq!(buckets[2].year, None);
        assert_eq!(buckets[2].urns, vec!["soundcloud:tracks:2"]);
    }

    #[test]
    fn groups_albums_descending_with_undated_last() {
        let items = vec![
            album("a1", Some(2013)),
            album("a2", None),
            album("a3", Some(2022)),
            album("a4", Some(2013)),
        ];
        let buckets = group_albums_by_year(&items);
        assert_eq!(buckets.len(), 3);
        assert_eq!(buckets[0].year, Some(2022));
        assert_eq!(buckets[0].albums.len(), 1);
        assert_eq!(buckets[1].year, Some(2013));
        assert_eq!(buckets[1].albums.len(), 2);
        assert_eq!(buckets[2].year, None);
        assert_eq!(buckets[2].albums[0].id, "a2");
    }
}

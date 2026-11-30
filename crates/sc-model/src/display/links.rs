use std::collections::HashMap;

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::fold::fold_name;
use super::split::split_names;
use super::title::track_display;
use crate::{EnrichmentArtist, Track};

const URI_COMPONENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'!')
    .remove(b'~')
    .remove(b'*')
    .remove(b'\'')
    .remove(b'(')
    .remove(b')');

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ArtistLinkItem {
    pub name: String,
    pub target: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct ParticipantsBreakdown {
    pub featured: Vec<EnrichmentArtist>,
    pub remixers: Vec<EnrichmentArtist>,
    pub producers: Vec<EnrichmentArtist>,
}

fn encode(value: &str) -> String {
    utf8_percent_encode(value, URI_COMPONENT).to_string()
}

fn artist_path(id: &str) -> String {
    format!("/artist/{}", encode(id))
}

fn user_path(urn: &str) -> String {
    format!("/user/{}", encode(urn))
}

fn put(targets: &mut HashMap<String, String>, name: &str, target: String) {
    if name.is_empty() {
        return;
    }
    let full_key = fold_name(name);
    if !full_key.is_empty() {
        targets.entry(full_key).or_insert_with(|| target.clone());
    }
    for part in split_names(name) {
        let key = fold_name(&part);
        if !key.is_empty() {
            targets.entry(key).or_insert_with(|| target.clone());
        }
    }
}

pub fn artist_link_items(track: &Track) -> Vec<ArtistLinkItem> {
    let display = track_display(track);
    let mut targets = HashMap::new();
    if let Some(enrichment) = &track.enrichment {
        if let Some(primary) = enrichment
            .primary_artist
            .as_ref()
            .filter(|a| !a.id.is_empty())
        {
            put(&mut targets, &primary.name, artist_path(&primary.id));
        }
        for participant in enrichment.participants.iter().flatten() {
            if !participant.artist.id.is_empty() {
                put(
                    &mut targets,
                    &participant.artist.name,
                    artist_path(&participant.artist.id),
                );
            }
        }
    }
    if !track.user.urn.is_empty() {
        put(
            &mut targets,
            &track.user.username,
            user_path(&track.user.urn),
        );
    }
    display
        .artist_names
        .into_iter()
        .map(|name| {
            let target = targets.get(&fold_name(&name)).cloned();
            ArtistLinkItem { name, target }
        })
        .collect()
}

pub fn artist_target(track: &Track) -> Option<String> {
    let linked = artist_link_items(track)
        .into_iter()
        .find_map(|item| item.target);
    linked.or_else(|| (!track.user.urn.is_empty()).then(|| user_path(&track.user.urn)))
}

pub fn album_target(track: &Track) -> Option<String> {
    let album = track.enrichment.as_ref()?.album.as_ref()?;
    (!album.id.is_empty()).then(|| format!("/album/{}", encode(&album.id)))
}

pub fn participants(track: &Track, roles: &[&str]) -> Option<ParticipantsBreakdown> {
    let items = track
        .enrichment
        .as_ref()?
        .participants
        .as_ref()?
        .iter()
        .filter(|p| roles.contains(&p.role.as_str()))
        .collect::<Vec<_>>();
    let by_role = |role: &str| -> Vec<EnrichmentArtist> {
        items
            .iter()
            .filter(|p| p.role == role)
            .map(|p| p.artist.clone())
            .collect()
    };
    let featured = by_role("featured");
    let remixers = by_role("remixer");
    let producers = by_role("producer");
    if featured.is_empty() && remixers.is_empty() && producers.is_empty() {
        return None;
    }
    Some(ParticipantsBreakdown {
        featured,
        remixers,
        producers,
    })
}

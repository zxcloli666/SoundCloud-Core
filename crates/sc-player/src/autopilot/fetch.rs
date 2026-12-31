mod wave;
mod wave_params;

use std::collections::HashSet;

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use sc_api::{Api, ApiError, Call};
use sc_model::Track;
use serde::Deserialize;
use serde_json::Value;

pub(crate) use wave::{wave, wave_preview};

pub(crate) const LIKES_PATH: &str = "/me/likes/tracks";
const SUPERLIKES_PATH: &str = "/superlikes";
const ALL_PAGE: usize = 200;
const IDS_MAX: usize = 100;
const NOT_THERE: [u16; 3] = [403, 404, 502];

const COMPONENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'!')
    .remove(b'~')
    .remove(b'*')
    .remove(b'\'')
    .remove(b'(')
    .remove(b')');

#[derive(Deserialize, Default)]
#[serde(default)]
struct Page {
    collection: Vec<Value>,
    has_more: bool,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Superlikes {
    collection: Vec<Value>,
    next_href: Option<String>,
}

pub(crate) fn playlist_path(urn: &str) -> String {
    format!("/playlists/{}/tracks", segment(urn))
}

pub(crate) fn superlikes_link(offset: usize, size: usize) -> String {
    format!("?limit={size}&offset={offset}")
}

pub(crate) async fn page(
    api: &Api,
    path: &str,
    size: usize,
    page: usize,
) -> Result<(Vec<Track>, bool), ApiError> {
    let call = Call::get(path).query("limit", size).query("page", page);
    let page: Page = api.call(call).await?;
    Ok((tracks(page.collection), page.has_more))
}

pub(crate) async fn all_pages(api: &Api, path: &str) -> Result<Vec<Track>, ApiError> {
    let mut all = Vec::new();
    let mut seen = HashSet::new();
    for at in 0.. {
        let (batch, more) = page(api, path, ALL_PAGE, at).await?;
        let previous = all.len();
        all.extend(batch.into_iter().filter(|t| seen.insert(t.urn.clone())));
        if !more || all.len() == previous {
            break;
        }
    }
    Ok(all)
}

pub(crate) async fn superlikes(
    api: &Api,
    link: &str,
) -> Result<(Vec<Track>, Option<String>), ApiError> {
    let page: Superlikes = api
        .call(Call::get(format!("{SUPERLIKES_PATH}{link}")))
        .await?;
    let next = page.next_href.filter(|next| !next.is_empty());
    Ok((tracks(page.collection), next))
}

pub(crate) async fn all_superlikes(api: &Api, size: usize) -> Result<Vec<Track>, ApiError> {
    let mut all = Vec::new();
    let mut seen = HashSet::new();
    let mut link = Some(superlikes_link(0, size));
    let mut visited = HashSet::new();
    while let Some(current) = link {
        if !visited.insert(current.clone()) {
            break;
        }
        let (batch, next) = superlikes(api, &current).await?;
        all.extend(
            batch
                .into_iter()
                .filter(|track| seen.insert(track.urn.clone())),
        );
        link = next;
    }
    Ok(all)
}

pub(crate) async fn related(api: &Api, urn: &str, limit: usize) -> Result<Vec<Track>, ApiError> {
    let call = Call::get(format!("/tracks/{}/related", segment(urn)))
        .query("limit", limit)
        .query("page", 0)
        .silent(&NOT_THERE);
    match api.call::<Page>(call).await {
        Ok(page) => Ok(tracks(page.collection)),
        Err(error)
            if error
                .status()
                .is_some_and(|status| NOT_THERE.contains(&status)) =>
        {
            Ok(Vec::new())
        }
        Err(error) => Err(error),
    }
}

pub(crate) async fn by_urns(api: &Api, urns: Vec<String>) -> Vec<Track> {
    let mut seen = HashSet::new();
    let wanted: Vec<String> = urns
        .into_iter()
        .filter(|urn| seen.insert(urn.clone()))
        .take(IDS_MAX)
        .collect();
    if wanted.is_empty() {
        return Vec::new();
    }
    let call = Call::get("/tracks")
        .query("limit", wanted.len())
        .query("page", 0)
        .query("ids", wanted.join(","));
    match api.call::<Page>(call).await {
        Ok(page) => tracks(page.collection),
        Err(error) => {
            tracing::debug!(%error, "[Player] tracks by ids failed");
            Vec::new()
        }
    }
}

pub(crate) fn segment(raw: &str) -> String {
    utf8_percent_encode(raw, COMPONENT).to_string()
}

fn tracks(values: Vec<Value>) -> Vec<Track> {
    values
        .into_iter()
        .filter_map(|value| serde_json::from_value(value).ok())
        .collect()
}

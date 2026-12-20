use sc_api::{Api, ApiError, Call};
use sc_model::WebProfile;
use serde::Deserialize;
use serde_json::Value;

use crate::collection::CollectionSync;
use crate::items::{Item, UserExtra, parse, parse_all};
use crate::keys::{ItemKind, ListKey};
use crate::pages::{self, PageData};
use crate::plans::{Paging, Plan};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Next {
    Page(usize),
    Href(String),
    Offset(usize),
    Cursor(String, usize),
    Seeds(Box<crate::discovery::search::Seeds>),
}

pub(crate) struct Page {
    pub items: Vec<Item>,
    pub next: Option<Next>,
    pub sync: Option<CollectionSync>,
    pub total: Option<u64>,
    pub doc: Option<PageData>,
    pub capped: bool,
}

impl Page {
    pub(crate) fn of(items: Vec<Item>, next: Option<Next>, doc: Option<PageData>) -> Self {
        Self {
            items,
            next,
            sync: None,
            total: None,
            doc,
            capped: false,
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct CursorPage {
    items: Vec<Value>,
    next_cursor: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Vibe {
    items: Vec<Value>,
    atmosphere: Atmosphere,
    status: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct Atmosphere {
    top_genres: Vec<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Paged {
    collection: Vec<Value>,
    has_more: bool,
    page_size: Option<usize>,
    next_href: Option<String>,
    total: Option<u64>,
    sync: Option<CollectionSync>,
}

#[derive(Deserialize)]
struct Featured {
    #[serde(rename = "type")]
    kind: String,
    data: Value,
}

#[derive(Deserialize)]
struct Holders {
    #[serde(default)]
    playlists: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Subscription {
    premium: bool,
    star_since: Option<i64>,
}

pub(crate) async fn page(
    api: &Api,
    key: &ListKey,
    plan: &Plan,
    at: Option<&Next>,
) -> Result<Page, ApiError> {
    match plan.paging {
        Paging::Pages(size) | Paging::First(size) | Paging::PageSized(size) => {
            let number = match at {
                Some(Next::Page(number)) => *number,
                _ => 0,
            };
            let call = Call::get(&plan.path)
                .query("limit", size)
                .query("page", number);
            let body: Paged = api.call(asked(call, plan)).await?;
            let more = match plan.paging {
                Paging::Pages(_) => body.has_more,
                Paging::PageSized(size) => {
                    let page_size = body.page_size.unwrap_or(size);
                    page_size > 0 && body.collection.len() >= page_size
                }
                _ => false,
            };
            let (items, doc) = match key {
                ListKey::SearchLyrics { .. } => lyrics(body.collection),
                _ => (parse_all(plan.kind, body.collection), None),
            };
            Ok(Page {
                next: more.then_some(Next::Page(number + 1)),
                sync: body.sync,
                ..Page::of(items, None, doc)
            })
        }
        Paging::Cursor(size) => {
            let path = match at {
                Some(Next::Href(href)) => cursor_path(&plan.path, href),
                _ => format!("{}?limit={size}", plan.path),
            };
            let body: Paged = api.call(Call::get(path)).await?;
            Ok(Page {
                items: parse_all(plan.kind, body.collection),
                next: body
                    .next_href
                    .filter(|href| !href.is_empty())
                    .map(Next::Href),
                sync: body.sync,
                ..Page::of(Vec::new(), None, None)
            })
        }
        Paging::Offset(size) => {
            let offset = match at {
                Some(Next::Offset(offset)) => *offset,
                _ => 0,
            };
            let call = Call::get(&plan.path)
                .query("limit", size)
                .query("offset", offset);
            let body: Paged = api.call(call).await?;
            let total = body.total.unwrap_or_default();
            let next = offset + size;
            Ok(Page {
                items: parse_all(plan.kind, body.collection),
                next: ((next as u64) < total).then_some(Next::Offset(next)),
                sync: body.sync,
                total: Some(total),
                ..Page::of(Vec::new(), None, None)
            })
        }
        Paging::Collection => {
            let body: Paged = api.call(Call::get(&plan.path)).await?;
            Ok(Page {
                sync: body.sync,
                ..Page::of(parse_all(plan.kind, body.collection), None, None)
            })
        }
        Paging::Single => single(api, key, plan).await,
        Paging::Catalog(size, most) => {
            let (cursor, done) = match at {
                Some(Next::Cursor(cursor, done)) => (Some(cursor.as_str()), *done),
                _ => (None, 0),
            };
            let mut call = asked(Call::get(&plan.path), plan);
            if let Some(cursor) = cursor {
                call = call.query("cursor", cursor);
            }
            let body: CursorPage = api.call(call.query("limit", size)).await?;
            let cursor = body.next_cursor.filter(|cursor| !cursor.is_empty());
            let last = done + 1 >= most;
            Ok(Page {
                capped: last && cursor.is_some(),
                ..Page::of(
                    parse_all(plan.kind, body.items),
                    cursor
                        .filter(|_| !last)
                        .map(|cursor| Next::Cursor(cursor, done + 1)),
                    None,
                )
            })
        }
        Paging::Idle | Paging::Wave(_) | Paging::Seeds(_) | Paging::Own => {
            Ok(Page::of(Vec::new(), None, None))
        }
    }
}

pub(crate) async fn probe(api: &Api, plan: &Plan) -> Result<(CollectionSync, bool), ApiError> {
    let call = Call::get(&plan.path).query("limit", 1).query("page", 0);
    let body: Paged = api.call(call).await?;
    Ok((body.sync.unwrap_or_default(), !body.collection.is_empty()))
}

async fn single(api: &Api, key: &ListKey, plan: &Plan) -> Result<Page, ApiError> {
    let mut doc = None;
    let items = match key {
        ListKey::Featured => featured(api).await?,
        ListKey::SearchTracks { .. } => {
            let body: Vibe = api.call(asked(Call::get(&plan.path), plan)).await?;
            let preparing = body.status.as_deref() == Some("preparing");
            doc = Some(PageData::Vibe {
                genres: body.atmosphere.top_genres,
                preparing,
                slow: false,
            });
            if preparing {
                Vec::new()
            } else {
                parse_all(ItemKind::Track, body.items)
            }
        }
        ListKey::UserExtra { urn } => vec![extra(api, &plan.path, urn).await?],
        ListKey::PlaylistsWith { .. } => {
            let holders: Holders = api.call(Call::get(&plan.path)).await?;
            holders.playlists.into_iter().map(Item::Urn).collect()
        }
        ListKey::Artist { .. }
        | ListKey::Album { .. }
        | ListKey::ArtistAlbums { .. }
        | ListKey::ArtistStar { .. }
        | ListKey::UserAura { .. }
        | ListKey::Stats { .. }
        | ListKey::DiscoverAlbumFeed { .. }
        | ListKey::DiscoverYears { .. }
        | ListKey::DiscoverTags { .. }
        | ListKey::DiscoverSpotlight { .. }
        | ListKey::DiscoverCharts { .. }
        | ListKey::DiscoverSummary => {
            let value: Value = api.call(asked(Call::get(&plan.path), plan)).await?;
            let (items, page) = pages::single(key, value)
                .ok_or_else(|| ApiError::Decode(format!("{} page does not parse", key.name())))?;
            doc = Some(page);
            items
        }
        _ => {
            let value: Value = api.call(Call::get(&plan.path)).await?;
            parse(plan.kind, value).into_iter().collect()
        }
    };
    Ok(Page::of(items, None, doc))
}

fn asked(mut call: Call, plan: &Plan) -> Call {
    for (name, value) in &plan.query {
        call = call.query(name, value);
    }
    if plan.search {
        call = call.quiet();
    }
    match plan.timeout {
        Some(timeout) => call.timeout(timeout),
        None => call,
    }
}

fn lyrics(hits: Vec<Value>) -> (Vec<Item>, Option<PageData>) {
    let mut lines = crate::pages::wave::Lines::new();
    let mut items = Vec::new();
    for mut hit in hits {
        let line = hit["matchedLine"].as_str().map(str::to_owned);
        let Some(item) = parse(ItemKind::Track, hit["track"].take()) else {
            continue;
        };
        if let Some(line) = line.filter(|line| !line.is_empty()) {
            lines.insert(item.id().to_string(), line);
        }
        items.push(item);
    }
    (items, Some(PageData::Lyrics { lines }))
}

async fn featured(api: &Api) -> Result<Vec<Item>, ApiError> {
    let answer: Option<Featured> = api.call(Call::get("/featured")).await?;
    let Some(featured) = answer else {
        return Ok(Vec::new());
    };
    let kind = match featured.kind.as_str() {
        "track" => ItemKind::Track,
        "playlist" => ItemKind::Playlist,
        "user" => ItemKind::User,
        _ => return Ok(Vec::new()),
    };
    Ok(parse(kind, featured.data).into_iter().collect())
}

async fn extra(api: &Api, user_path: &str, urn: &str) -> Result<Item, ApiError> {
    let profiles = api.call::<Vec<WebProfile>>(Call::get(format!("{user_path}/web-profiles")));
    let subscription = api.call::<Subscription>(Call::get(format!("{user_path}/subscription")));
    let (profiles, subscription) = tokio::join!(profiles, subscription);
    if let (Err(error), Err(_)) = (&profiles, &subscription) {
        return Err(error.clone());
    }
    let subscription = subscription.ok();
    Ok(Item::Extra(
        urn.to_string(),
        UserExtra {
            web_profiles: profiles.ok(),
            premium: subscription.as_ref().map(|answer| answer.premium),
            star_since: subscription.and_then(|answer| answer.star_since),
        },
    ))
}

fn cursor_path(base: &str, href: &str) -> String {
    if href.starts_with('?') {
        return format!("{base}{href}");
    }
    let path = href
        .split_once("://")
        .and_then(|(_, rest)| rest.find('/').map(|at| &rest[at..]))
        .unwrap_or(href);
    path.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cursor_is_a_query_or_a_link() {
        assert_eq!(
            cursor_path("/dislikes", "?limit=50&offset=50"),
            "/dislikes?limit=50&offset=50"
        );
        assert_eq!(
            cursor_path("/dislikes", "/dislikes?offset=9"),
            "/dislikes?offset=9"
        );
        assert_eq!(
            cursor_path(
                "/superlikes",
                "https://api.scnative.dev/superlikes?offset=50"
            ),
            "/superlikes?offset=50"
        );
    }
}

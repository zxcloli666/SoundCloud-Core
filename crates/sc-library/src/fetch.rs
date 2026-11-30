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
}

pub(crate) struct Page {
    pub items: Vec<Item>,
    pub next: Option<Next>,
    pub sync: Option<CollectionSync>,
    pub total: Option<u64>,
    pub doc: Option<PageData>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Paged {
    collection: Vec<Value>,
    has_more: bool,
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
        Paging::Pages(size) | Paging::First(size) => {
            let number = match at {
                Some(Next::Page(number)) => *number,
                _ => 0,
            };
            let call = Call::get(&plan.path)
                .query("limit", size)
                .query("page", number);
            let body: Paged = api.call(call).await?;
            let more = body.has_more && matches!(plan.paging, Paging::Pages(_));
            Ok(Page {
                items: parse_all(plan.kind, body.collection),
                next: more.then_some(Next::Page(number + 1)),
                sync: body.sync,
                total: None,
                doc: None,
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
                total: None,
                doc: None,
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
                doc: None,
            })
        }
        Paging::Collection => {
            let body: Paged = api.call(Call::get(&plan.path)).await?;
            Ok(Page {
                items: parse_all(plan.kind, body.collection),
                next: None,
                sync: body.sync,
                total: None,
                doc: None,
            })
        }
        Paging::Single => single(api, key, plan).await,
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
        | ListKey::Stats { .. } => {
            let value: Value = api.call(Call::get(&plan.path)).await?;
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
    Ok(Page {
        items,
        next: None,
        sync: None,
        total: None,
        doc,
    })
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

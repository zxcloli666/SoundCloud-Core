mod anchors;
mod clusters;
pub(crate) mod feed;
pub(crate) mod filter;
pub(crate) mod genre;
pub(crate) mod home;
pub(crate) mod link;
pub(crate) mod moments;
pub(crate) mod play;
mod play_shelf;
mod refresh;
pub(crate) mod releases;
pub(crate) mod releases_model;
pub(crate) mod releases_notify;
pub(crate) mod resolved;
pub(crate) mod search;
pub(crate) mod session;
pub(crate) mod typing;
mod wave_steer;

use sc_api::ApiError;
use sc_player::{WaveAsk, WaveSeed};

use crate::fetch::{Next, Page};
use crate::items::Item;
use crate::keys::ListKey;
use crate::library::Library;
use crate::plans::{Paging, Plan};

impl Library {
    pub(crate) async fn own_page(
        &self,
        key: &ListKey,
        plan: &Plan,
        at: Option<&Next>,
    ) -> Result<Page, ApiError> {
        match (key, plan.paging) {
            (ListKey::HomeWave | ListKey::SimilarWave { .. } | ListKey::ArtistWave { .. }, _) => {
                self.clusters_page(key, plan).await
            }
            (ListKey::DiscoverFeed, _) => self.feed_page().await,
            (ListKey::Related { urn, limit }, _) => {
                let tracks = self.0.player.related(urn, *limit as usize).await?;
                Ok(Page::of(tracks_of(tracks), None, None))
            }
            (ListKey::Releases, _) => self.releases_page(at).await,
            (ListKey::SearchWave { mode, q }, Paging::Seeds(limit)) => {
                self.seeds_page(*mode, q, limit, at).await
            }
            (ListKey::Moments { .. } | ListKey::MomentsTeaser, Paging::Wave(limit)) => {
                self.moments_page(key, limit, at).await
            }
            _ => Ok(Page::of(Vec::new(), None, None)),
        }
    }

    async fn moments_page(
        &self,
        key: &ListKey,
        limit: usize,
        at: Option<&Next>,
    ) -> Result<Page, ApiError> {
        let cursor = match at {
            Some(Next::Href(cursor)) => Some(cursor.clone()),
            _ => None,
        };
        if let (ListKey::Moments { start }, None) = (key, &cursor)
            && let Some(teaser) = self.take_teaser()
        {
            return Ok(self.lead_with(start.as_deref(), teaser).await);
        }
        let ask = WaveAsk {
            seed: WaveSeed::User,
            cursor,
            limit,
            moments: true,
        };
        let batch = self.0.player.wave(ask).await;
        let urns: Vec<String> = batch.tracks.iter().map(|t| t.urn.clone()).collect();
        if matches!(key, ListKey::Moments { .. }) {
            if at.is_none() {
                self.start_session(key, &urns, batch.cursor.clone());
            } else {
                self.extend_session(key, &urns, Some(batch.cursor.as_str()));
            }
        }
        let next = (!batch.tracks.is_empty() && !batch.cursor.is_empty())
            .then_some(Next::Href(batch.cursor));
        let page = Page::of(tracks_of(batch.tracks), next, None);
        Ok(match key {
            ListKey::Moments { start: Some(start) } if at.is_none() => {
                self.lead_with(Some(start), page).await
            }
            _ => page,
        })
    }

    fn take_teaser(&self) -> Option<Page> {
        let (items, next) = {
            let queries = self.queries();
            let teaser = queries.map.get(&ListKey::MomentsTeaser)?;
            (teaser.items.clone(), teaser.next.clone())
        };
        let tracks: Vec<Item> = items
            .iter()
            .filter_map(|urn| self.0.entities.track(urn))
            .map(|track| Item::Track(Box::new(track)))
            .collect();
        if tracks.is_empty() {
            return None;
        }
        self.reset(&ListKey::MomentsTeaser);
        Some(Page::of(tracks, next, None))
    }

    async fn lead_with(&self, start: Option<&str>, mut page: Page) -> Page {
        let Some(start) = start else {
            return page;
        };
        page.items.retain(|item| item.id() != start);
        let lead = match self.0.entities.track(start) {
            Some(track) => Some(track),
            None => self
                .0
                .player
                .tracks_by_urns(vec![start.to_string()])
                .await
                .into_iter()
                .next(),
        };
        if let Some(track) = lead {
            page.items.insert(0, Item::Track(Box::new(track)));
        }
        page
    }
}

pub(crate) fn tracks_of(tracks: Vec<sc_model::Track>) -> Vec<Item> {
    tracks
        .into_iter()
        .map(|track| Item::Track(Box::new(track)))
        .collect()
}

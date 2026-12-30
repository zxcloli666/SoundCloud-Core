use std::collections::HashSet;
use std::time::Duration;

use sc_api::ApiError;

use super::tracks_of;
use crate::fetch::Page;
use crate::keys::ListKey;
use crate::library::{Library, lock};
use crate::pages::{ClusterId, PageData};
use crate::plans::Plan;

impl Library {
    pub(crate) async fn next_home_station(
        &self,
        plan: &Plan,
        station: ClusterId,
    ) -> Result<Page, ApiError> {
        let key = ListKey::HomeWave;
        let mut fresh = self.clusters_page_with_session(&key, plan, false).await?;
        let Some(PageData::Clusters { clusters, .. }) = &mut fresh.doc else {
            return Err(ApiError::Decode("no station tracks".into()));
        };
        clusters.retain(|c| c.id == station);
        fresh.items.clear();
        Ok(fresh)
    }

    pub(crate) fn merge_station(
        current: &mut PageData,
        fresh: PageData,
        station: ClusterId,
    ) -> bool {
        let (
            PageData::Clusters { clusters, .. },
            PageData::Clusters {
                clusters: candidates,
                ..
            },
        ) = (current, fresh)
        else {
            return false;
        };
        let Some(mut candidate) = candidates.into_iter().find(|c| c.id == station) else {
            tracing::debug!(?station, "[Library] station refresh missing cluster");
            return false;
        };
        let mut known: HashSet<String> = clusters
            .iter()
            .flat_map(|c| c.tracks.iter().cloned())
            .collect();
        candidate.tracks.retain(|urn| known.insert(urn.clone()));
        let had_neighbors = !candidate.neighbors.is_empty();
        let mut remaining: HashSet<&String> = candidate.tracks.iter().collect();
        candidate
            .neighbors
            .retain(|n| remaining.remove(&n.track_urn));
        if candidate.tracks.is_empty() || (had_neighbors && candidate.neighbors.is_empty()) {
            tracing::debug!(
                ?station,
                "[Library] station refresh returned no fresh tracks"
            );
            return false;
        }
        if let Some(slot) = clusters.iter_mut().find(|c| c.id == station) {
            *slot = candidate;
        } else {
            clusters.push(candidate);
        }
        true
    }

    pub(crate) async fn next_home_wave(&self) -> Option<Result<Page, ApiError>> {
        let key = ListKey::HomeWave;
        let (mut page, mut seen) = {
            let queries = self.queries();
            let query = queries.map.get(&key)?;
            (
                query.page.clone()?,
                query.items.iter().cloned().collect::<HashSet<_>>(),
            )
        };
        let PageData::Clusters { clusters, .. } = &mut page else {
            return None;
        };
        let wave = clusters
            .iter_mut()
            .find(|cluster| cluster.id == ClusterId::Wave)?;
        seen.extend(wave.tracks.iter().cloned());
        let cursor = lock(&self.0.waves)
            .sessions
            .get(&key)
            .map(|session| {
                seen.extend(session.recent.iter().cloned());
                session
                    .refresh
                    .as_ref()
                    .map(|(_, cursor)| cursor.clone())
                    .unwrap_or_else(|| session.cursor.clone())
            })
            .filter(|value| !value.is_empty())
            .or_else(|| wave.cursor.clone());
        seen.extend(self.0.player.tracks().into_iter().map(|t| t.urn.clone()));
        let Ok((mut tracks, cursor)) = tokio::time::timeout(
            Duration::from_secs(18),
            self.fill_excluding(&key, Vec::new(), cursor, &seen),
        )
        .await
        else {
            return Some(Err(ApiError::Decode("wave deadline exceeded".into())));
        };
        tracks.retain(|t| !seen.contains(&t.urn));
        if tracks.is_empty() {
            return Some(Err(ApiError::Decode("no fresh wave tracks".into())));
        }
        wave.tracks = tracks.iter().map(|track| track.urn.clone()).collect();
        wave.cursor = (!cursor.is_empty()).then_some(cursor);
        Some(Ok(Page::of(tracks_of(tracks), None, Some(page))))
    }
}

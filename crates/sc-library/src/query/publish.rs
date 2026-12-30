use std::collections::HashMap;

use crate::collection::{CollectionSync, info, state_of};
use crate::keys::ListKey;
use crate::library::{Library, now_ms};
use crate::pages::{ClusterId, PageData};
use crate::query::{Load, Queries, Query};
use crate::sort::sort_urns;
use crate::view::{CollectionInfo, ListView};
use crate::wait::anchor;

pub(crate) const PARTIAL_REFETCH_LIMIT: u32 = 20;

impl Library {
    pub(crate) fn publish(&self, key: &ListKey) {
        let keep = self.feed_filter(key);
        let sort = self.sort_for(key);
        let hidden = matches!(
            key,
            ListKey::Comments { .. } | ListKey::TimedComments { .. }
        )
        .then(|| self.hidden_comments());
        let mut queries = self.queries();
        let Queries { map, anchors } = &mut *queries;
        let Some(query) = map.get(key) else {
            return;
        };
        let mut view = view_of(query, anchors, now_ms());
        if let Some(keep) = keep {
            keep.apply(&mut view, query, &self.0.entities);
        }
        if let Some(hidden) = hidden
            && !hidden.is_empty()
        {
            view.items.retain(|urn| !hidden.contains(urn));
        }
        sort_urns(&mut view.items, sort, &self.0.entities);
        let stations = (*key == ListKey::HomeWave).then(|| stations_of(&view));
        let id = key.id();
        if self
            .0
            .lists
            .read(&id, |known| *known != view)
            .unwrap_or(true)
        {
            self.0.lists.set(&id, view);
        }
        drop(queries);
        if let Some((shown, loaded)) = stations {
            self.home_stations(shown, loaded);
        }
    }
}

fn stations_of(view: &ListView) -> (Vec<ClusterId>, bool) {
    let shown = match &view.page {
        Some(PageData::Clusters { clusters, .. }) => {
            clusters.iter().map(|cluster| cluster.id).collect()
        }
        _ => Vec::new(),
    };
    (shown, !view.loading)
}

fn view_of(query: &Query, anchors: &mut HashMap<String, u64>, now: u64) -> ListView {
    let running = query.run.as_ref().map(|run| run.load);
    let loaded = query.loaded_at.is_some();
    ListView {
        kind: query.kind,
        items: query.items.clone(),
        loading: !loaded && running.is_some() && query.items.is_empty(),
        fetching: running.is_some(),
        loading_more: running == Some(Load::More),
        more: query.next.is_some(),
        capped: query.capped,
        error: query.error.clone(),
        updated_at: query.updated_at,
        total: query.total,
        sync: query
            .head()
            .map(|head| collection(query, head, anchors, now, loaded)),
        page: query.page.clone(),
    }
}

fn collection(
    query: &Query,
    head: &CollectionSync,
    anchors: &mut HashMap<String, u64>,
    now: u64,
    loaded: bool,
) -> CollectionInfo {
    let (partial, stalled) = if query.plan.popular {
        (query.partial, query.loads >= PARTIAL_REFETCH_LIMIT)
    } else {
        let queued_out = head.stalled_from().is_some_and(|from| from <= now);
        (head.partial(), query.stalled || queued_out)
    };
    let state = state_of(head, partial, stalled);
    let since = anchor(
        anchors,
        &query.key.id(),
        loaded.then_some(state),
        head.queued_since.as_deref(),
        now,
    );
    info(head, state, query.error.is_some(), query.updated_at, since)
}

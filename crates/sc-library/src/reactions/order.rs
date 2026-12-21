use std::collections::HashMap;
use std::sync::Arc;

use sc_api::Call;
use sc_cache::Place;
use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};
use serde_json::json;
use ts_rs::TS;

use crate::LibraryNotice;
use crate::keys::ListKey;
use crate::library::Library;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "to", rename_all = "snake_case")]
pub enum OrderTarget {
    Top,
    Bottom,
    After { urn: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum OrderList {
    Likes,
    Superlikes,
}

impl OrderList {
    fn key(self) -> ListKey {
        match self {
            Self::Likes => ListKey::Likes,
            Self::Superlikes => ListKey::Superlikes,
        }
    }

    fn path(self) -> &'static str {
        match self {
            Self::Likes => "/me/likes/tracks/order",
            Self::Superlikes => "/superlikes/order",
        }
    }

    fn missing(self) -> &'static str {
        match self {
            Self::Likes => "like_not_found",
            Self::Superlikes => "superlike_not_found",
        }
    }
}

#[derive(Default)]
pub(crate) struct Orders {
    lists: HashMap<OrderList, Order>,
}

#[derive(Default)]
struct Order {
    pending: u32,
    moved: bool,
    out_of_sync: bool,
    queue: Arc<tokio::sync::Mutex<()>>,
}

impl Library {
    pub async fn order(&self, list: OrderList, urn: &str, target: OrderTarget) -> bool {
        let queue = {
            let mut orders = self.orders();
            let order = orders.lists.entry(list).or_default();
            order.pending += 1;
            order.queue.clone()
        };
        let (undo, out_of_sync) = self.place(&list.key(), urn, &target, true);
        if out_of_sync {
            self.order_state(list, |order| order.out_of_sync = true);
        }
        let turn = queue.lock().await;
        let call = Call::post(list.path()).json(&body(urn, &target)).quiet();
        let ok = match self.0.api.call::<IgnoredAny>(call).await {
            Ok(_) => {
                self.order_state(list, |order| order.moved = true);
                if list == OrderList::Likes {
                    self.0.cache.offline_place_liked(urn, &place_of(target));
                }
                true
            }
            Err(error) => {
                tracing::warn!("[Library] order move failed: {error}");
                self.order_state(list, |order| order.out_of_sync = true);
                if let Some(undo) = undo {
                    self.place(&list.key(), urn, &undo, false);
                }
                self.0.notice.emit(&LibraryNotice::OrderFailed {
                    list,
                    changed: error.code().as_deref() == Some(list.missing()),
                });
                false
            }
        };
        self.settle_order(list);
        drop(turn);
        ok
    }

    pub async fn reset_order(&self, list: OrderList) -> bool {
        let queue = self.orders().lists.entry(list).or_default().queue.clone();
        let _turn = queue.lock().await;
        let call = Call::post(list.path())
            .json(&json!({ "action": "reset" }))
            .quiet();
        if let Err(error) = self.0.api.call::<IgnoredAny>(call).await {
            tracing::warn!("[Library] order reset failed: {error}");
            return false;
        }
        self.order_changed(list);
        self.reset(&list.key());
        if list == OrderList::Likes {
            let library = self.clone();
            self.0
                .runtime
                .spawn(async move { library.all_liked().await });
        }
        true
    }

    pub(crate) fn note_list_fetch(&self, key: &ListKey) {
        let list = match key {
            ListKey::Likes => OrderList::Likes,
            ListKey::Superlikes => OrderList::Superlikes,
            _ => return,
        };
        self.order_state(list, |order| {
            if order.pending > 0 {
                order.out_of_sync = true;
            }
        });
    }

    fn settle_order(&self, list: OrderList) {
        let (moved, out_of_sync) = {
            let mut orders = self.orders();
            let order = orders.lists.entry(list).or_default();
            order.pending = order.pending.saturating_sub(1);
            if order.pending > 0 {
                return;
            }
            (
                std::mem::take(&mut order.moved),
                std::mem::take(&mut order.out_of_sync),
            )
        };
        if moved {
            self.order_changed(list);
        }
        if out_of_sync {
            let key = list.key();
            self.invalidate(|known| *known == key);
        }
    }

    fn order_changed(&self, list: OrderList) {
        if list != OrderList::Likes {
            return;
        }
        self.drop_all_likes();
        if let Some(me) = self.me() {
            let likes = ListKey::UserLikes { urn: me };
            self.invalidate(|key| *key == likes);
        }
    }

    fn order_state(&self, list: OrderList, change: impl FnOnce(&mut Order)) {
        change(self.orders().lists.entry(list).or_default());
    }

    fn place(
        &self,
        key: &ListKey,
        urn: &str,
        target: &OrderTarget,
        moving: bool,
    ) -> (Option<OrderTarget>, bool) {
        let (undo, out_of_sync) = {
            let mut queries = self.queries();
            let Some(query) = queries
                .map
                .get_mut(key)
                .filter(|query| query.loaded_at.is_some())
            else {
                return (None, false);
            };
            let at = query.items.iter().position(|item| item == urn);
            if !moving && at.is_none() {
                return (None, false);
            }
            let mut fetching = false;
            if moving && let Some(run) = query.run.take() {
                run.task.abort();
                query.seq += 1;
                fetching = true;
            }
            let undo = at.map(|at| match at {
                0 => OrderTarget::Top,
                at => OrderTarget::After {
                    urn: query.items[at - 1].clone(),
                },
            });
            if let Some(at) = at {
                query.items.remove(at);
            }
            let point = match target {
                OrderTarget::Top => Some(0),
                OrderTarget::Bottom => query.next.is_none().then_some(query.items.len()),
                OrderTarget::After { urn } => query
                    .items
                    .iter()
                    .position(|item| item == urn)
                    .map(|at| at + 1),
            };
            if let Some(point) = point {
                query.items.insert(point, urn.to_string());
            }
            (undo, fetching || (point.is_none() && at.is_some()))
        };
        self.publish(key);
        (undo, out_of_sync)
    }
}

fn place_of(target: OrderTarget) -> Place {
    match target {
        OrderTarget::Top => Place::Top,
        OrderTarget::Bottom => Place::Bottom,
        OrderTarget::After { urn } => Place::After { urn },
    }
}

fn body(urn: &str, target: &OrderTarget) -> serde_json::Value {
    match target {
        OrderTarget::Top => json!({ "action": "move_to_top", "track": urn }),
        OrderTarget::Bottom => json!({ "action": "move_to_bottom", "track": urn }),
        OrderTarget::After { urn: after } => {
            json!({ "action": "move_after", "track": urn, "after": after })
        }
    }
}

use std::collections::HashSet;
use std::sync::atomic::Ordering;

use sc_api::ApiError;
use sc_model::{Track, User};
use serde::Serialize;
use tokio::sync::Mutex;
use ts_rs::TS;

use crate::items::Item;
use crate::keys::ListKey;
use crate::library::Library;
use crate::plans::{Paging, Plan};

pub const OWNED_KEY: &str = "library.owned";

const ALL_PAGE: usize = 200;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct Owned {
    pub epoch: u64,
}

pub(crate) struct Walked<T> {
    owner: String,
    epoch: u64,
    items: Vec<T>,
}

impl Library {
    pub async fn all_superlikes(&self) -> Result<Vec<Track>, ApiError> {
        let key = ListKey::Superlikes;
        let plan = key.plan();
        self.walk_owned(&self.0.all_superlikes, &key, &plan, |item| match item {
            Item::Track(track) => Some(*track),
            _ => None,
        })
        .await
    }

    pub async fn all_followings(&self) -> Result<Vec<User>, ApiError> {
        let key = ListKey::Followings;
        let plan = Plan {
            paging: Paging::Pages(ALL_PAGE),
            ..key.plan()
        };
        self.walk_owned(&self.0.all_followings, &key, &plan, |item| match item {
            Item::User(profile) => Some(profile.user),
            _ => None,
        })
        .await
    }

    pub(crate) fn owned_changed(&self) {
        self.0.owned_epoch.fetch_add(1, Ordering::SeqCst);
        self.0.owned.update(|owned| owned.epoch += 1);
    }

    pub(crate) fn forget_owned(&self) {
        self.0.owned_epoch.fetch_add(1, Ordering::SeqCst);
        if self.0.owned.read(|owned| *owned != Owned::default()) {
            self.0.owned.set(Owned::default());
        }
    }

    async fn walk_owned<T: Clone>(
        &self,
        cache: &Mutex<Option<Walked<T>>>,
        key: &ListKey,
        plan: &Plan,
        pick: fn(Item) -> Option<T>,
    ) -> Result<Vec<T>, ApiError> {
        let Some(owner) = self.me() else {
            return Ok(Vec::new());
        };
        let mut cache = cache.lock().await;
        let epoch = self.0.owned_epoch.load(Ordering::SeqCst);
        if let Some(known) = cache
            .as_ref()
            .filter(|known| known.owner == owner && known.epoch == epoch)
        {
            return Ok(known.items.clone());
        }
        let mut items = Vec::new();
        let mut seen = HashSet::new();
        let mut at = None;
        loop {
            let page = self.page(key, plan, at.as_ref()).await?;
            items.extend(
                page.items
                    .into_iter()
                    .filter(|item| seen.insert(item.id().to_string()))
                    .filter_map(pick),
            );
            at = page.next;
            if at.is_none() {
                break;
            }
        }
        *cache = Some(Walked {
            owner,
            epoch,
            items: items.clone(),
        });
        Ok(items)
    }
}

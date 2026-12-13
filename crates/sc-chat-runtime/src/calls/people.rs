use std::sync::Arc;

use sc_chat::api::Api;
use sc_chat::sc_chat_wire::msg::is_webhook_user;
use sc_chat::{ChatResult, UserCard, UserId, UserRef};
use tokio::task::JoinSet;

use super::convert;
use crate::Runtime;
use crate::bounds::{CARDS_MAX, PEOPLE_MAX};

impl Runtime {
    pub async fn people(&self, ids: Vec<UserId>) -> ChatResult<Vec<UserRef>> {
        let mut ids = ids;
        ids.sort();
        ids.dedup();
        ids.truncate(PEOPLE_MAX);
        self.named(ids).await
    }

    pub(super) async fn named(&self, ids: Vec<UserId>) -> ChatResult<Vec<UserRef>> {
        let wanted = ids.clone();
        let mut known = self
            .inner
            .blocking(move |core| Ok(convert::people(&core.store, &wanted)))
            .await?;
        let unknown: Vec<UserId> = known
            .iter()
            .filter(|user| user.name == user.id && !is_webhook_user(&user.id))
            .map(|user| user.id.clone())
            .take(CARDS_MAX)
            .collect();
        if unknown.is_empty() {
            return Ok(known);
        }
        let fetched = cards(self.inner.api.clone(), unknown).await;
        if !fetched.is_empty() {
            let users = fetched.clone();
            self.inner
                .blocking(move |core| core.store.put_users(&users))
                .await?;
        }
        for user in fetched {
            if let Some(slot) = known.iter_mut().find(|known| known.id == user.id) {
                *slot = user;
            }
        }
        Ok(known)
    }
}

async fn cards(api: Arc<Api>, ids: Vec<UserId>) -> Vec<UserRef> {
    let mut tasks = JoinSet::new();
    for id in ids {
        let api = api.clone();
        tasks.spawn(async move { api.user_card(&id).await.ok() });
    }
    let mut users = Vec::new();
    while let Some(done) = tasks.join_next().await {
        if let Ok(Some(view)) = done {
            users.push(UserCard::from(&view).user);
        }
    }
    users
}

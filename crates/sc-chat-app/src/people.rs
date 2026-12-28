use std::collections::{BTreeSet, HashSet};

use sc_chat::sc_chat_wire::msg::is_webhook_user;
use sc_chat::{ConvId, UserCard, UserId, UserRef};
use sc_chat_runtime::Status;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::chat::Chat;

const TYPING_NAMES: usize = 3;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ChatUser {
    pub id: UserId,
    pub name: String,
    pub avatar: Option<String>,
    pub sc_urn: Option<String>,
    pub blocked: bool,
    pub mutual: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ChatTyping {
    pub names: Vec<String>,
    pub more: u32,
}

impl ChatUser {
    fn of(user: &UserRef, blocked: &BTreeSet<UserId>, mutual: bool) -> Self {
        Self {
            id: user.id.clone(),
            name: user.name.clone(),
            avatar: user.avatar_url.clone(),
            sc_urn: user_urn(&user.id),
            blocked: blocked.contains(&user.id),
            mutual,
        }
    }
}

fn user_urn(id: &str) -> Option<String> {
    if !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()) {
        return Some(format!("soundcloud:users:{id}"));
    }
    let digits = id.strip_prefix("scd_")?;
    if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
        return Some(format!("scd:users:{id}"));
    }
    None
}

impl Chat {
    pub(crate) async fn know_people(&self, conv: ConvId) {
        let wanted: Vec<UserId> = {
            let state = self.state();
            let Some(thread) = state.threads.get(&conv) else {
                return;
            };
            let mut ids: HashSet<UserId> = thread
                .window
                .messages
                .iter()
                .map(|message| message.sender.clone())
                .collect();
            ids.extend(thread.members.iter().map(|member| member.user.id.clone()));
            ids.extend(
                thread
                    .summary
                    .as_ref()
                    .and_then(|s| s.peer.as_ref().map(|p| p.id.clone())),
            );
            ids.into_iter()
                .filter(|id| {
                    let named = state
                        .known_users
                        .get(id)
                        .is_some_and(|(known, _)| known.name != known.id);
                    !id.is_empty() && !is_webhook_user(id) && !named
                })
                .collect()
        };
        if wanted.is_empty() {
            return;
        }
        match self.0.runtime.people(wanted).await {
            Ok(users) => {
                for user in &users {
                    self.publish_user(user, None);
                }
                self.publish_typing();
            }
            Err(error) => tracing::info!(%error, "chat people were not read"),
        }
    }

    pub(crate) fn publish_user(&self, user: &UserRef, mutual: Option<bool>) {
        let mut state = self.state();
        let named = state
            .known_users
            .get(&user.id)
            .is_some_and(|(known, _)| known.name != known.id);
        if user.name == user.id && named {
            return;
        }
        let blocked = self.0.status.borrow().blocked.clone();
        let mutual = mutual
            .or_else(|| state.known_users.get(&user.id).map(|(_, m)| *m))
            .unwrap_or(false);
        state
            .known_users
            .insert(user.id.clone(), (user.clone(), mutual));
        if !self.drawing() {
            return;
        }
        let family = &self.0.slices.users;
        let view = ChatUser::of(user, &blocked, mutual);
        if family
            .read(&user.id, |current| *current != view)
            .unwrap_or(true)
        {
            family.set(&user.id, view);
        }
    }

    pub(crate) async fn user_card(&self, user: &UserId) -> sc_chat::ChatResult<UserCard> {
        let card = self.0.runtime.user_card(user).await?;
        self.publish_user(&card.user, Some(card.contact));
        Ok(card)
    }

    pub(crate) fn republish_users(&self) {
        if !self.drawing() {
            return;
        }
        let state = self.state();
        let blocked = self.0.status.borrow().blocked.clone();
        let family = &self.0.slices.users;
        for (id, (user, mutual)) in &state.known_users {
            let view = ChatUser::of(user, &blocked, *mutual);
            if family.read(id, |current| *current != view).unwrap_or(true) {
                family.set(id, view);
            }
        }
    }

    pub(crate) fn blocked_changed(&self, status: &Status) {
        if !self.drawing() {
            return;
        }
        let _state = self.state();
        let family = &self.0.slices.users;
        for id in family.ids() {
            let blocked = status.blocked.contains(&id);
            if family
                .read(&id, |user| user.blocked != blocked)
                .unwrap_or(false)
            {
                family.update(&id, |user| user.blocked = blocked);
            }
        }
    }

    pub(crate) fn publish_typing(&self) {
        if !self.drawing() {
            return;
        }
        let state = self.state();
        let status = self.0.status.borrow().clone();
        let family = &self.0.slices.typing;
        let mut kept = HashSet::new();
        for (conv, users) in &status.typing {
            let shown: Vec<&UserId> = users
                .iter()
                .filter(|user| !status.blocked.contains(*user))
                .collect();
            if shown.is_empty() {
                continue;
            }
            let key = conv.to_string();
            let view = ChatTyping {
                names: shown
                    .iter()
                    .take(TYPING_NAMES)
                    .map(|user| {
                        state
                            .known_users
                            .get(*user)
                            .map(|(u, _)| u.name.clone())
                            .unwrap_or_else(|| (*user).clone())
                    })
                    .collect(),
                more: shown.len().saturating_sub(TYPING_NAMES) as u32,
            };
            if family
                .read(&key, |current| *current != view)
                .unwrap_or(true)
            {
                family.set(&key, view);
            }
            kept.insert(key);
        }
        for key in family.ids() {
            if !kept.contains(&key) {
                family.remove(&key);
            }
        }
    }

    pub(crate) fn forget_people(&self) {
        self.state().known_users.clear();
        let slices = &self.0.slices;
        for id in slices.users.ids() {
            slices.users.remove(&id);
        }
        for id in slices.typing.ids() {
            slices.typing.remove(&id);
        }
    }
}

#[cfg(test)]
#[path = "people_tests.rs"]
mod tests;

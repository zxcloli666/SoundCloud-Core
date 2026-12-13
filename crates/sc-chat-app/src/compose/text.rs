use std::collections::HashSet;

use sc_chat::sc_chat_wire::msg::is_webhook_user;
use sc_chat::{ConvId, ConversationKind, TEXT_MAX, UserId, UserRef};
use sc_rpc::RpcError;

use super::links::find_links;
use super::mention::{ChatMention, candidates, people, query_at};
use super::rich::{MentionPick, compose_rich};
use super::{ChatCompose, ComposeMode, Gates};
use crate::chat::{Chat, State};

const DRAFT_MS: u64 = 800;
const LINKS_MS: u64 = 350;

pub(crate) fn closed() -> RpcError {
    RpcError::new("closed", "the thread is not open")
}

impl Chat {
    pub(crate) fn compose_text(
        &self,
        conv: ConvId,
        text: String,
        caret: u32,
    ) -> Result<(), RpcError> {
        let me = self.0.status.borrow().chat.user_id.clone();
        let (changed, turn) = {
            let mut state = self.state();
            let known_users = &state.known_users;
            let thread = state.threads.get(&conv).ok_or_else(closed)?;
            let peer = thread
                .summary
                .as_ref()
                .and_then(|summary| summary.peer.clone());
            let mut pool = people(&thread.members, peer.as_ref(), me.as_deref());
            let is_group_like = thread.summary.as_ref().is_some_and(|s| {
                matches!(
                    s.kind,
                    ConversationKind::Group | ConversationKind::Public | ConversationKind::Room
                )
            });
            if is_group_like {
                let mut seen: HashSet<String> = pool.iter().map(|u| u.id.clone()).collect();
                for msg in &thread.window.messages {
                    if Some(msg.sender.as_str()) == me.as_deref()
                        || is_webhook_user(&msg.sender)
                        || !seen.insert(msg.sender.clone())
                    {
                        continue;
                    }
                    if let Some((user_ref, _)) = known_users.get(&msg.sender) {
                        pool.push(user_ref.clone());
                    } else if !msg.sender.is_empty() {
                        pool.push(UserRef {
                            id: msg.sender.clone(),
                            name: msg.sender.clone(),
                            avatar_url: None,
                            permalink: None,
                        });
                    }
                }
            }
            let thread = state.threads.get_mut(&conv).ok_or_else(closed)?;
            let compose = &mut thread.compose;
            let changed = compose.text != text;
            compose.text = text;
            compose.caret = caret;
            if compose.text.trim().is_empty() {
                compose.dismissed_links.clear();
            }
            let picks = std::mem::take(&mut compose.picks);
            compose.picks = picks
                .into_iter()
                .filter(|pick| compose.text.contains(&format!("@{}", pick.name)))
                .collect();
            compose.mention = query_at(&compose.text, caret)
                .map(|(query, start)| ChatMention {
                    candidates: candidates(&pool, &query),
                    query,
                    start,
                })
                .filter(|mention| !mention.candidates.is_empty());
            if changed {
                compose.turn += 1;
            }
            (changed, compose.turn)
        };
        self.publish_compose(conv);
        if changed {
            self.arm_compose(conv, turn);
            self.send_typing(conv);
        }
        Ok(())
    }

    pub(crate) fn compose_pick_mention(&self, conv: ConvId, user: UserId) -> Result<(), RpcError> {
        let turn = {
            let mut state = self.state();
            let thread = state.threads.get_mut(&conv).ok_or_else(closed)?;
            let compose = &mut thread.compose;
            let Some(mention) = compose.mention.take() else {
                return Ok(());
            };
            let Some(picked) = mention
                .candidates
                .iter()
                .find(|user_ref| user_ref.id == user)
            else {
                return Ok(());
            };
            let units: Vec<u16> = compose.text.encode_utf16().collect();
            let start = (mention.start as usize).min(units.len());
            let end = (compose.caret as usize).clamp(start, units.len());
            let inserted = format!("@{} ", picked.name);
            let mut text = String::from_utf16_lossy(&units[..start]);
            text.push_str(&inserted);
            text.push_str(&String::from_utf16_lossy(&units[end..]));
            let mut picks = compose.picks.clone();
            picks.retain(|existing| existing.user_id != picked.id);
            picks.push(MentionPick {
                user_id: picked.id.clone(),
                name: picked.name.clone(),
            });
            compose.replace(text, picks);
            compose.caret = (start + inserted.encode_utf16().count()) as u32;
            compose.turn += 1;
            compose.turn
        };
        self.publish_compose(conv);
        self.arm_compose(conv, turn);
        Ok(())
    }

    pub(crate) fn compose_view(&self, state: &State, conv: ConvId) -> Option<ChatCompose> {
        let now = self.0.clock.now_ms();
        let (paused, blocked, text_max) = {
            let status = self.0.status.borrow();
            let text_max = status
                .config
                .as_ref()
                .map_or(TEXT_MAX as u32, |c| c.limits.text_max);
            (status.chat.send_paused, status.blocked.clone(), text_max)
        };
        let thread = state.threads.get(&conv)?;
        let public = state.public_room.as_ref().filter(|room| room.id == conv);
        let room_muted_until = state
            .room_gates
            .get(&conv)
            .and_then(|gate| gate.muted_until);
        let (attach_gate, attach_max, attach_left, attach_full, room_host) =
            self.compose_attach_state(state, conv);
        Some(thread.compose.view(&Gates {
            summary: thread.summary.as_ref(),
            paused,
            blocked: &blocked,
            public,
            room_muted_until,
            text_max,
            now,
            attach_gate,
            attach_max,
            attach_left,
            attach_full,
            room_host,
        }))
    }

    pub(crate) fn publish_compose(&self, conv: ConvId) {
        if !self.drawing() {
            return;
        }
        let state = self.state();
        let Some(view) = self.compose_view(&state, conv) else {
            return;
        };
        let family = &self.0.slices.compose;
        let key = conv.to_string();
        if family
            .read(&key, |current| *current != view)
            .unwrap_or(true)
        {
            family.set(&key, view);
        }
    }

    pub(crate) fn compose_changed(&self, conv: ConvId) {
        let turn = {
            let mut state = self.state();
            let Some(thread) = state.threads.get_mut(&conv) else {
                return;
            };
            thread.compose.turn += 1;
            thread.compose.turn
        };
        self.arm_compose(conv, turn);
    }

    fn arm_compose(&self, conv: ConvId, turn: u64) {
        for (wait, links) in [(LINKS_MS, true), (DRAFT_MS, false)] {
            let weak = self.weak();
            let clock = self.0.clock.clone();
            self.0.handle.spawn(async move {
                clock.sleep(wait).await;
                let Some(inner) = weak.upgrade() else {
                    return;
                };
                let chat = Chat(inner);
                let current = chat.state().threads.get(&conv).map(|t| t.compose.turn);
                if current != Some(turn) {
                    return;
                }
                if links {
                    chat.detect_links(conv);
                } else {
                    chat.flush_draft(conv).await;
                }
            });
        }
    }

    fn detect_links(&self, conv: ConvId) {
        {
            let mut state = self.state();
            let Some(thread) = state.threads.get_mut(&conv) else {
                return;
            };
            let compose = &mut thread.compose;
            let found = find_links(&compose.text);
            let kept: Vec<_> = found
                .into_iter()
                .filter(|link| !compose.dismissed_links.contains(&link.url))
                .map(|link| {
                    compose
                        .links
                        .iter()
                        .find(|known| known.url == link.url)
                        .cloned()
                        .unwrap_or(link)
                })
                .collect();
            compose.links = kept;
        }
        self.publish_compose(conv);
        self.resolve_links(conv);
    }

    pub(crate) async fn flush_draft(&self, conv: ConvId) {
        let draft = {
            let mut state = self.state();
            let Some(thread) = state.threads.get_mut(&conv) else {
                return;
            };
            let compose = &mut thread.compose;
            if compose.mode == ComposeMode::Edit || compose.text == compose.saved {
                return;
            }
            compose.saved = compose.text.clone();
            compose_rich(&compose.text, &compose.picks)
        };
        match self.0.runtime.save_draft(conv, Some(draft)).await {
            Ok(()) => self.0.refresh.notify_one(),
            Err(error) => tracing::info!(%error, "chat draft was not saved"),
        }
    }

    fn send_typing(&self, conv: ConvId) {
        let typing = self
            .0
            .slices
            .settings
            .read(|settings| settings.as_ref().is_none_or(|settings| settings.typing));
        let empty = self
            .state()
            .threads
            .get(&conv)
            .is_none_or(|thread| thread.compose.text.trim().is_empty());
        if !typing || empty {
            return;
        }
        let runtime = self.0.runtime.clone();
        self.0.handle.spawn(async move {
            if let Err(error) = runtime.typing(conv).await {
                tracing::debug!(%error, "chat typing was not sent");
            }
        });
    }
}

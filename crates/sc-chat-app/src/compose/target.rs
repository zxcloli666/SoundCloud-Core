use sc_chat::{ClientId, ConvId, DeleteScope, MemberState, MessageBody, MessageTarget};
use sc_rpc::RpcError;

use super::ComposeMode;
use super::rich::{composer_text, mention_picks};
use super::text::closed;
use crate::actions::editable;
use crate::chat::Chat;

impl Chat {
    pub(crate) fn compose_reply(
        &self,
        conv: ConvId,
        target: Option<ClientId>,
    ) -> Result<(), RpcError> {
        {
            let mut state = self.state();
            let thread = state.threads.get_mut(&conv).ok_or_else(closed)?;
            let _post = thread.compose.try_post()?;
            let seq = match target {
                Some(target) => {
                    let seq = thread.window.find(target).and_then(|message| message.seq);
                    Some((
                        target,
                        seq.ok_or_else(|| RpcError::new("invalid", "not sent"))?,
                    ))
                }
                None => None,
            };
            let compose = &mut thread.compose;
            if compose.mode == ComposeMode::Edit {
                compose.finish_edit();
            }
            compose.mode = if seq.is_some() {
                ComposeMode::Reply
            } else {
                ComposeMode::New
            };
            compose.target = seq.map(|(target, _)| target);
            compose.target_seq = seq.map(|(_, seq)| seq);
        }
        self.publish_compose(conv);
        Ok(())
    }

    pub(crate) async fn compose_edit(
        &self,
        conv: ConvId,
        target: Option<ClientId>,
    ) -> Result<(), RpcError> {
        let now = self.0.clock.now_ms();
        let dropped = {
            let mut state = self.state();
            let thread = state.threads.get_mut(&conv).ok_or_else(closed)?;
            let _post = thread.compose.try_post()?;
            match target {
                Some(target) => {
                    let active = thread
                        .summary
                        .as_ref()
                        .is_none_or(|s| s.state == MemberState::Active);
                    if !active {
                        return Err(RpcError::new("forbidden", "the message can not be edited"));
                    }
                    let message = thread
                        .window
                        .find(target)
                        .filter(|message| editable(message, now))
                        .ok_or_else(|| {
                            RpcError::new("forbidden", "the message can not be edited")
                        })?;
                    let MessageBody::Text(rich) = &message.body else {
                        return Err(RpcError::new("forbidden", "the message can not be edited"));
                    };
                    let (text, picks, seq, orig) = (
                        composer_text(rich),
                        mention_picks(rich),
                        message.seq,
                        rich.clone(),
                    );
                    let compose = &mut thread.compose;
                    if compose.mode != ComposeMode::Edit {
                        compose.stash = Some((compose.text.clone(), compose.picks.clone()));
                    }
                    compose.mode = ComposeMode::Edit;
                    compose.target = Some(target);
                    compose.target_seq = seq;
                    compose.edit_original = Some(orig);
                    compose.item = None;
                    compose.failed = false;
                    compose.replace(text, picks);
                    None
                }
                None => {
                    let compose = &mut thread.compose;
                    let dropped = compose.item.filter(|_| compose.failed);
                    if compose.mode == ComposeMode::Edit {
                        compose.finish_edit();
                    }
                    dropped
                }
            }
        };
        if let Some(item) = dropped {
            let target = MessageTarget::Pending(item);
            let dropped = self.0.runtime.delete_message(conv, target, DeleteScope::Me);
            if let Err(error) = dropped.await {
                tracing::info!(%error, "chat failed edit was not dropped");
            }
            self.settle_thread(conv).await;
        }
        self.publish_compose(conv);
        Ok(())
    }

    pub(crate) async fn compose_edit_last(&self, conv: ConvId) -> Result<(), RpcError> {
        let now = self.0.clock.now_ms();
        let last = {
            let state = self.state();
            let thread = state.threads.get(&conv).ok_or_else(closed)?;
            thread
                .window
                .messages
                .iter()
                .rev()
                .find(|message| editable(message, now))
                .map(|message| message.client_id)
        };
        match last {
            Some(last) => self.compose_edit(conv, Some(last)).await,
            None => Ok(()),
        }
    }
}

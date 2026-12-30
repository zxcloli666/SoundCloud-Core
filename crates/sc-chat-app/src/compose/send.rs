use sc_chat::{ConvId, EMBEDS_MAX, RichText, SendInput, Seq};
use sc_rpc::RpcError;
use tokio::sync::OwnedMutexGuard;
use uuid::Uuid;

use super::ComposeMode;
use super::draft::Submission;
use super::rich::compose_rich;
use super::text::closed;
use crate::actions::is_public_staff;
use crate::chat::{Chat, State};
use crate::error::rpc_error;
use crate::public::NEWCOMER_WINDOW_MS;

enum Ask {
    Send(SendInput, Option<Uuid>),
    Edit(Seq, RichText),
    EditUnchanged,
}

impl Chat {
    pub(crate) async fn compose_send(&self, conv: ConvId) -> Result<(), RpcError> {
        let (ask, version, post) = {
            let state = self.state();
            let view = self.compose_view(&state, conv).ok_or_else(closed)?;
            if !view.can_send {
                let code = view
                    .hint
                    .and_then(|hint| serde_json::to_value(hint).ok())
                    .and_then(|value| value.as_str().map(str::to_owned))
                    .unwrap_or_else(|| "empty".to_owned());
                return Err(RpcError::new(code, "the message can not be sent now"));
            }
            let embeds_max = self
                .0
                .status
                .borrow()
                .config
                .as_ref()
                .map_or(EMBEDS_MAX, |c| c.limits.embeds_max as usize);
            let thread = state.threads.get(&conv).ok_or_else(closed)?;
            let compose = &thread.compose;
            let post = compose.try_post()?;
            let rich = compose_rich(&compose.text, &compose.picks);
            let ask = match (compose.mode, compose.target_seq) {
                (ComposeMode::Edit, Some(_)) if compose.edit_original.as_ref() == Some(&rich) => {
                    Ask::EditUnchanged
                }
                (ComposeMode::Edit, Some(seq)) => Ask::Edit(seq, rich),
                (mode, target) => Ask::Send(
                    SendInput {
                        conversation_id: conv,
                        client_id: Some(Uuid::new_v4()),
                        text: rich,
                        reply_to: target.filter(|_| mode == ComposeMode::Reply),
                        embeds: compose.embeds(embeds_max),
                        forward: None,
                    },
                    compose.album.filter(|_| !compose.attached.is_empty()),
                ),
            };
            (
                ask,
                Submission::capture(thread.opened, compose, state.user.clone()),
                post,
            )
        };
        match ask {
            Ask::Send(input, album) => self.send_post(conv, input, album, version, post).await,
            Ask::Edit(seq, rich) => self.send_edit(conv, seq, rich, version, post).await,
            Ask::EditUnchanged => {
                {
                    let mut state = self.state();
                    let State { user, threads, .. } = &mut *state;
                    if let Some(thread) = threads.get_mut(&conv)
                        && thread.opened == version.opened
                        && version.belongs_to(&thread.compose, user.as_deref())
                        && version.current(&thread.compose)
                    {
                        thread.compose.finish_edit();
                    }
                }
                drop(post);
                self.publish_compose(conv);
                Ok(())
            }
        }
    }

    async fn send_post(
        &self,
        conv: ConvId,
        input: SendInput,
        album: Option<Uuid>,
        version: Submission,
        post: OwnedMutexGuard<()>,
    ) -> Result<(), RpcError> {
        self.reattach(conv).await?;
        {
            let state = self.state();
            let thread = state.threads.get(&conv).ok_or_else(closed)?;
            if thread.opened != version.opened
                || !version.belongs_to(&thread.compose, state.user.as_deref())
                || !version.current(&thread.compose)
            {
                return Err(RpcError::new("changed", "the draft has changed"));
            }
        }
        let sent = match album {
            Some(album) => self.0.media.uploads().send_album(input, album).await,
            None => self.0.runtime.send(input).await,
        };
        let message = sent.map_err(rpc_error)?;
        let now = self.0.clock.now_ms();
        {
            let mut state = self.state();
            let State { user, threads, .. } = &mut *state;
            let Some(thread) = threads.get_mut(&conv) else {
                return Ok(());
            };
            if !version.posted(&mut thread.compose, user.as_deref(), album) {
                return Ok(());
            }
            if thread.window.find(message.client_id).is_none() {
                thread.window.absorb_live(vec![message]);
            }
            let (slow, staff) = thread.summary.as_ref().map_or((0, false), |summary| {
                (
                    i64::from(summary.slow_mode_s) * 1_000,
                    is_public_staff(summary),
                )
            });
            if let Some(album) = album {
                self.mark_album_posted(&mut state, album);
            }
            if let Some(room) = state.public_room.as_mut().filter(|room| room.id == conv) {
                if !staff && slow > 0 {
                    room.next_send_at = Some(now + slow);
                }
                if !staff && room.newcomer_until.is_none() {
                    room.newcomer_until = Some(now + NEWCOMER_WINDOW_MS);
                }
            }
        }
        self.arm_public(conv);
        drop(post);
        self.flush_draft(conv).await;
        self.0.refresh.notify_one();
        self.settle_thread(conv).await;
        Ok(())
    }

    async fn send_edit(
        &self,
        conv: ConvId,
        seq: Seq,
        rich: RichText,
        version: Submission,
        post: OwnedMutexGuard<()>,
    ) -> Result<(), RpcError> {
        let queued = self
            .0
            .runtime
            .edit(conv, seq, rich)
            .await
            .map_err(rpc_error)?;
        {
            let mut state = self.state();
            let State { user, threads, .. } = &mut *state;
            if let Some(thread) = threads.get_mut(&conv)
                && version.belongs_to(&thread.compose, user.as_deref())
                && thread.opened == version.opened
                && version.current(&thread.compose)
            {
                thread.stamp += 1;
                thread.compose.item = Some(queued.client_id);
                thread.compose.failed = false;
            }
        }
        drop(post);
        self.settle_thread(conv).await;
        Ok(())
    }
}

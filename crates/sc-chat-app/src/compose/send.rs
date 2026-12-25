use sc_chat::embeds::validate;
use sc_chat::{ClientId, ConvId, EMBEDS_MAX, Embed, MessageRef, RichText, SendInput, Seq};
use sc_rpc::RpcError;
use uuid::Uuid;

use super::ComposeMode;
use super::draft::Submission;
use super::rich::compose_rich;
use super::text::closed;
use crate::actions::is_public_staff;
use crate::args_thread::ChatShareResult;
use crate::chat::Chat;
use crate::error::rpc_error;
use crate::public::NEWCOMER_WINDOW_MS;

enum Ask {
    Send(SendInput, Option<Uuid>),
    Edit(Seq, RichText),
    EditUnchanged,
}

impl Chat {
    pub(crate) async fn compose_send(&self, conv: ConvId) -> Result<(), RpcError> {
        let view = self.compose_view(&self.state(), conv).ok_or_else(closed)?;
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
        let (ask, version) = {
            let state = self.state();
            let thread = state.threads.get(&conv).ok_or_else(closed)?;
            let compose = &thread.compose;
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
            (ask, Submission::capture(thread.opened, compose))
        };
        match ask {
            Ask::Send(input, album) => self.send_post(conv, input, album, version).await,
            Ask::Edit(seq, rich) => self.send_edit(conv, seq, rich, version).await,
            Ask::EditUnchanged => {
                if let Some(thread) = self.state().threads.get_mut(&conv)
                    && thread.opened == version.opened
                    && version.current(&thread.compose)
                {
                    thread.compose.finish_edit();
                }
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
    ) -> Result<(), RpcError> {
        self.reattach(conv).await?;
        let write = version.lock.lock().await;
        if !self.state().threads.get(&conv).is_some_and(|thread| {
            thread.opened == version.opened && thread.compose.rev == version.rev
        }) {
            return Err(closed());
        }
        let sent = match album {
            Some(album) => {
                let res = self.0.media.uploads().send_album(input, album).await;
                if res.is_ok() {
                    self.mark_album_posted(album);
                }
                res
            }
            None => self.0.runtime.send(input).await,
        };
        let message = sent.map_err(rpc_error)?;
        let now = self.0.clock.now_ms();
        {
            let mut state = self.state();
            let (slow, staff) = state
                .threads
                .get(&conv)
                .and_then(|thread| thread.summary.as_ref())
                .map_or((0, false), |summary| {
                    (
                        i64::from(summary.slow_mode_s) * 1_000,
                        is_public_staff(summary),
                    )
                });
            if let Some(room) = state.public_room.as_mut().filter(|room| room.id == conv) {
                if !staff && slow > 0 {
                    room.next_send_at = Some(now + slow);
                }
                if room.newcomer_max.is_some() && room.newcomer_until.is_none() {
                    room.newcomer_until = Some(now + NEWCOMER_WINDOW_MS);
                }
            }
            if let Some(thread) = state.threads.get_mut(&conv) {
                if thread.window.find(message.client_id).is_none() {
                    thread.window.absorb_live(vec![message]);
                }
                if thread.opened == version.opened {
                    version.posted(&mut thread.compose, album);
                }
            }
        }
        self.arm_public(conv);
        self.write_draft(conv, &version.lock).await;
        drop(write);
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
    ) -> Result<(), RpcError> {
        let queued = self
            .0
            .runtime
            .edit(conv, seq, rich)
            .await
            .map_err(rpc_error)?;
        {
            let mut state = self.state();
            if let Some(thread) = state.threads.get_mut(&conv)
                && thread.opened == version.opened
                && version.current(&thread.compose)
            {
                thread.stamp += 1;
                thread.compose.item = Some(queued.client_id);
                thread.compose.failed = false;
            }
        }
        self.settle_thread(conv).await;
        Ok(())
    }

    pub(crate) async fn forward(
        &self,
        from: ConvId,
        ids: Vec<ClientId>,
        to: ConvId,
    ) -> Result<(), RpcError> {
        let seqs: Vec<Seq> = {
            let state = self.state();
            let thread = state.threads.get(&from).ok_or_else(closed)?;
            ids.iter()
                .filter_map(|id| thread.window.find(*id).and_then(|message| message.seq))
                .collect()
        };
        if seqs.is_empty() {
            return Err(RpcError::new("invalid", "nothing to forward"));
        }
        for seq in seqs {
            let input = SendInput {
                conversation_id: to,
                client_id: Some(Uuid::new_v4()),
                text: RichText {
                    text: String::new(),
                    spans: Vec::new(),
                },
                reply_to: None,
                embeds: Vec::new(),
                forward: Some(MessageRef {
                    conversation_id: from,
                    seq,
                }),
            };
            let message = self.0.runtime.send(input).await.map_err(rpc_error)?;
            let open = {
                let mut state = self.state();
                state
                    .threads
                    .get_mut(&to)
                    .map(|thread| {
                        if thread.window.find(message.client_id).is_none() {
                            thread.window.absorb_live(vec![message]);
                        }
                    })
                    .is_some()
            };
            if open {
                self.settle_thread(to).await;
            }
        }
        Ok(())
    }

    pub(crate) async fn share_embed(
        &self,
        convs: Vec<ConvId>,
        embed: Embed,
        comment: Option<String>,
    ) -> Result<ChatShareResult, RpcError> {
        let valid =
            validate(&embed).map_err(|_| RpcError::new("invalid", "the embed is not valid"))?;
        let text = comment
            .as_deref()
            .map(|c| compose_rich(c, &[]))
            .unwrap_or(RichText {
                text: String::new(),
                spans: Vec::new(),
            });
        let mut sent = Vec::new();
        let mut failed = Vec::new();
        for conv in convs {
            let input = SendInput {
                conversation_id: conv,
                client_id: Some(Uuid::new_v4()),
                text: text.clone(),
                reply_to: None,
                embeds: vec![valid.clone()],
                forward: None,
            };
            match self.0.runtime.send(input).await {
                Ok(message) => {
                    sent.push(conv);
                    let open = {
                        let mut state = self.state();
                        state
                            .threads
                            .get_mut(&conv)
                            .map(|thread| {
                                if thread.window.find(message.client_id).is_none() {
                                    thread.window.absorb_live(vec![message]);
                                }
                            })
                            .is_some()
                    };
                    if open {
                        self.settle_thread(conv).await;
                    }
                }
                Err(_) => failed.push(conv),
            }
        }
        if !sent.is_empty() {
            self.0.refresh.notify_one();
        }
        Ok(ChatShareResult { sent, failed })
    }
}

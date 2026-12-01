use sc_chat::{ClientId, ConvId, MessageRef, RichText, SendInput, Seq};
use sc_rpc::RpcError;
use uuid::Uuid;

use super::ComposeMode;
use super::rich::compose_rich;
use super::text::closed;
use crate::chat::Chat;
use crate::error::rpc_error;

enum Ask {
    Send(SendInput, Option<Uuid>),
    Edit(Seq, RichText),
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
        let ask = {
            let state = self.state();
            let compose = &state.threads.get(&conv).ok_or_else(closed)?.compose;
            let rich = compose_rich(&compose.text, &compose.picks);
            match (compose.mode, compose.target_seq) {
                (ComposeMode::Edit, Some(seq)) => Ask::Edit(seq, rich),
                (mode, target) => Ask::Send(
                    SendInput {
                        conversation_id: conv,
                        client_id: Some(Uuid::new_v4()),
                        text: rich,
                        reply_to: target.filter(|_| mode == ComposeMode::Reply),
                        embeds: compose.embeds(),
                        forward: None,
                    },
                    compose.album.filter(|_| !compose.attached.is_empty()),
                ),
            }
        };
        match ask {
            Ask::Send(input, album) => self.send_post(conv, input, album).await,
            Ask::Edit(seq, rich) => self.send_edit(conv, seq, rich).await,
        }
    }

    async fn send_post(
        &self,
        conv: ConvId,
        input: SendInput,
        album: Option<Uuid>,
    ) -> Result<(), RpcError> {
        self.reattach(conv).await?;
        let sent = match album {
            Some(album) => self.0.media.uploads().send_album(input, album).await,
            None => self.0.runtime.send(input).await,
        };
        let message = sent.map_err(rpc_error)?;
        let now = self.0.clock.now_ms();
        {
            let mut state = self.state();
            let slow = state.threads.get(&conv).and_then(|thread| {
                thread
                    .summary
                    .as_ref()
                    .map(|summary| i64::from(summary.slow_mode_s) * 1_000)
            });
            if let Some(room) = state.public_room.as_mut().filter(|room| room.id == conv)
                && let Some(slow) = slow.filter(|slow| *slow > 0)
            {
                room.next_send_at = Some(now + slow);
            }
            if let Some(thread) = state.threads.get_mut(&conv) {
                if thread.window.find(message.client_id).is_none() {
                    thread.window.absorb_live(vec![message]);
                }
                let compose = &mut thread.compose;
                compose.mode = ComposeMode::New;
                compose.target = None;
                compose.target_seq = None;
                compose.replace(String::new(), Vec::new());
                compose.saved = String::new();
                compose.turn += 1;
                compose.album = None;
                compose.attached.clear();
            }
        }
        self.arm_public(conv);
        if let Err(error) = self.0.runtime.save_draft(conv, None).await {
            tracing::info!(%error, "chat draft was not cleared");
        }
        self.0.refresh.notify_one();
        self.settle_thread(conv).await;
        Ok(())
    }

    async fn send_edit(&self, conv: ConvId, seq: Seq, rich: RichText) -> Result<(), RpcError> {
        let queued = self
            .0
            .runtime
            .edit(conv, seq, rich)
            .await
            .map_err(rpc_error)?;
        {
            let mut state = self.state();
            if let Some(thread) = state.threads.get_mut(&conv) {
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
}

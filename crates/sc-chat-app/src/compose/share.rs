use sc_chat::embeds::validate;
use sc_chat::{ClientId, ConvId, Embed, MessageRef, RichText, SendInput, Seq};
use sc_rpc::RpcError;
use uuid::Uuid;

use super::rich::compose_rich;
use super::text::closed;
use crate::args_thread::ChatShareResult;
use crate::chat::Chat;
use crate::error::rpc_error;

impl Chat {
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

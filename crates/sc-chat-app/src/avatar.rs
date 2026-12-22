use sc_chat::{ChatError, ConvId, ConversationKind, MemberRole, is_star_chat};
use sc_chat_media::Source;
use sc_rpc::RpcError;
use uuid::Uuid;

use crate::attach_gate::{ChatAttachError, ChatAttachGate};
use crate::chat::Chat;
use crate::error::rpc_error;

impl Chat {
    pub async fn pick_avatar(&self, conv: ConvId) -> Result<Option<Uuid>, ChatAttachError> {
        if is_star_chat(conv) {
            return Err(ChatAttachError::Error(ChatError::Invalid));
        }
        let media = self
            .0
            .runtime
            .config()
            .map(|config| config.media)
            .ok_or(ChatAttachError::Error(ChatError::NotReady))?;
        if !media.star {
            return Err(ChatAttachError::Gate {
                gate: ChatAttachGate::Locked,
                room_host: false,
            });
        }
        if !media.uploads {
            return Err(ChatAttachError::Gate {
                gate: ChatAttachGate::Paused,
                room_host: false,
            });
        }
        let allowed = self
            .0
            .runtime
            .blocking(move |core| {
                let Some(summary) = core.store.conversation(conv)? else {
                    return Err(ChatError::NotFound);
                };
                if summary.kind != ConversationKind::Group {
                    return Err(ChatError::Invalid);
                }
                if !matches!(summary.role, MemberRole::Owner | MemberRole::Admin) {
                    return Err(ChatError::Unavailable);
                }
                Ok(())
            })
            .await;
        allowed.map_err(ChatAttachError::Error)?;
        let Some(path) = self
            .pick_image(false)
            .await
            .map_err(|_| ChatAttachError::Error(ChatError::Invalid))?
            .into_iter()
            .next()
        else {
            return Ok(None);
        };
        let view = self
            .0
            .media
            .uploads()
            .avatar(conv, Source::Path(path))
            .await
            .map_err(ChatAttachError::Error)?;
        Ok(Some(view.id))
    }

    pub(crate) async fn avatar_pick(&self, conv: ConvId) -> Result<Option<Uuid>, RpcError> {
        self.pick_avatar(conv).await.map_err(|err| match err {
            ChatAttachError::Gate {
                gate: ChatAttachGate::Locked,
                ..
            } => rpc_error(ChatError::MediaStarRequired),
            ChatAttachError::Gate {
                gate: ChatAttachGate::Paused,
                ..
            } => rpc_error(ChatError::MediaUploadsPaused),
            ChatAttachError::Gate {
                gate: ChatAttachGate::RoomHost,
                ..
            } => rpc_error(ChatError::RoomStarRequired),
            ChatAttachError::Gate { .. } => rpc_error(ChatError::Unavailable),
            ChatAttachError::Error(error) => rpc_error(error),
        })
    }
}

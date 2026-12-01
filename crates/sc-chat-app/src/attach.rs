use std::path::{Path, PathBuf};

use sc_app::{FileFilter, OpenSpec, PickKind};
use sc_chat::{ChatError, ConvId, ConversationKind, MediaKind};
use sc_chat_media::{Source, parked};
use sc_rpc::RpcError;
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use uuid::Uuid;

use crate::chat::Chat;
use crate::compose::closed;
use crate::error::rpc_error;

pub(crate) const IMAGE_KINDS: [&str; 5] = ["png", "jpg", "jpeg", "webp", "gif"];
pub(crate) const ALBUM_MAX: u32 = 10;
pub(crate) const ROOM_ALBUM_MAX: u32 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ChatSkipReason {
    Type,
    Full,
    Invalid,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ChatSkip {
    pub name: String,
    pub reason: ChatSkipReason,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ChatAttached {
    pub added: Vec<Uuid>,
    pub skipped: Vec<ChatSkip>,
}

pub(crate) fn album_cap(configured: u32, room: bool) -> u32 {
    let cap = if room { ROOM_ALBUM_MAX } else { ALBUM_MAX };
    match configured {
        0 => cap,
        limit => limit.min(cap),
    }
}

fn image_named(name: &str) -> bool {
    let ext = Path::new(name)
        .extension()
        .and_then(|ext| ext.to_str())
        .map(str::to_ascii_lowercase);
    ext.is_none_or(|ext| IMAGE_KINDS.contains(&ext.as_str()))
}

fn skip(name: String, reason: ChatSkipReason) -> ChatSkip {
    ChatSkip { name, reason }
}

impl Chat {
    pub(crate) async fn pick_image(&self, many: bool) -> Result<Vec<PathBuf>, RpcError> {
        let spec = OpenSpec {
            kind: if many {
                PickKind::Files
            } else {
                PickKind::File
            },
            title: None,
            filter: Some(FileFilter::new(None, &IMAGE_KINDS)),
            directory: None,
        };
        Ok(self.0.picker.open(spec).await?)
    }

    pub(crate) async fn attach_pick(&self, conv: ConvId) -> Result<ChatAttached, RpcError> {
        self.attach_gate(conv)?;
        let paths = self.pick_image(true).await?;
        let items = paths
            .into_iter()
            .map(|path| {
                let name = path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                (name, Source::Path(path))
            })
            .collect();
        self.attach(conv, items).await
    }

    pub(crate) async fn attach_data(
        &self,
        conv: ConvId,
        name: String,
        bytes: Vec<u8>,
    ) -> Result<ChatAttached, RpcError> {
        self.attach_gate(conv)?;
        let source = Source::Data {
            name: name.clone(),
            bytes,
        };
        self.attach(conv, vec![(name, source)]).await
    }

    fn attach_gate(&self, conv: ConvId) -> Result<(), RpcError> {
        let media = self.0.runtime.config().map(|config| config.media);
        let Some(media) = media else {
            return Err(rpc_error(ChatError::NotReady));
        };
        if !media.uploads {
            return Err(rpc_error(ChatError::MediaUploadsPaused));
        }
        if !media.star {
            return Err(rpc_error(ChatError::MediaStarRequired));
        }
        let state = self.state();
        let thread = state.threads.get(&conv).ok_or_else(closed)?;
        if thread.compose.mode == crate::compose::ComposeMode::Edit {
            return Err(RpcError::new("editing", "attachments can not join an edit"));
        }
        Ok(())
    }

    async fn attach(
        &self,
        conv: ConvId,
        items: Vec<(String, Source)>,
    ) -> Result<ChatAttached, RpcError> {
        let _attaching = self.0.attaching.lock().await;
        let limits = self.0.runtime.config().map(|config| config.media.limits);
        let (mut album, taken, room) = {
            let state = self.state();
            let thread = state.threads.get(&conv).ok_or_else(closed)?;
            let room = thread
                .summary
                .as_ref()
                .is_some_and(|summary| summary.kind == ConversationKind::Room);
            (thread.compose.album, thread.compose.attached.len(), room)
        };
        let configured = limits.map_or(0, |limits| match room {
            true => limits.room_album_max,
            false => limits.album_max,
        });
        let mut left = (album_cap(configured, room) as usize).saturating_sub(taken);
        let mut done = ChatAttached::default();
        for (name, source) in items {
            if !image_named(&name) {
                done.skipped.push(skip(name, ChatSkipReason::Type));
                continue;
            }
            if left == 0 {
                done.skipped.push(skip(name, ChatSkipReason::Full));
                continue;
            }
            match self
                .0
                .media
                .uploads()
                .attach(conv, album, vec![source])
                .await
            {
                Ok(views) => {
                    left = left.saturating_sub(views.len());
                    for view in views {
                        album = Some(view.album);
                        done.added.push(view.id);
                    }
                }
                Err(ChatError::Invalid) => done.skipped.push(skip(name, ChatSkipReason::Invalid)),
                Err(error) => {
                    tracing::info!(%error, "chat attachment was not taken");
                    done.skipped.push(skip(name, ChatSkipReason::Failed));
                }
            }
        }
        if !done.added.is_empty() {
            {
                let mut state = self.state();
                if let Some(thread) = state.threads.get_mut(&conv) {
                    thread.compose.album = album;
                    thread.compose.attached.extend(done.added.iter().copied());
                }
            }
            self.publish_compose(conv);
        }
        Ok(done)
    }

    pub(crate) async fn attach_remove(&self, conv: ConvId, id: Uuid) -> Result<(), RpcError> {
        let ours = self
            .state()
            .threads
            .get(&conv)
            .is_some_and(|thread| thread.compose.attached.contains(&id));
        if !ours {
            return Err(RpcError::new(
                "invalid",
                "this attachment is not in the composer",
            ));
        }
        self.0.media.uploads().cancel(id).await.map_err(rpc_error)
    }

    pub(crate) async fn album_cancel(&self, conv: ConvId) -> Result<(), RpcError> {
        let album = {
            let mut state = self.state();
            let compose = &mut state.threads.get_mut(&conv).ok_or_else(closed)?.compose;
            compose.attached.clear();
            compose.album.take()
        };
        self.publish_compose(conv);
        match album {
            Some(album) => self
                .0
                .media
                .uploads()
                .cancel_album(album)
                .await
                .map_err(rpc_error),
            None => Ok(()),
        }
    }

    pub(crate) async fn recover_album(&self, conv: ConvId) {
        let found = self
            .0
            .runtime
            .blocking(move |core| {
                let mut albums: Vec<Uuid> = core
                    .store
                    .uploads()?
                    .into_iter()
                    .filter(|row| row.conversation_id == conv && row.kind == MediaKind::Image)
                    .map(|row| row.album)
                    .collect();
                albums.sort_unstable();
                albums.dedup();
                for album in albums {
                    if parked(&core.store, conv, album)?.is_none() {
                        return Ok(Some((album, core.store.album_uploads(album)?)));
                    }
                }
                Ok(None)
            })
            .await;
        let Ok(Some((album, mut rows))) = found else {
            return;
        };
        rows.sort_by_key(|row| row.position);
        {
            let mut state = self.state();
            let Some(thread) = state.threads.get_mut(&conv) else {
                return;
            };
            if thread.compose.album.is_some() {
                return;
            }
            thread.compose.album = Some(album);
            thread.compose.attached = rows.iter().map(|row| row.id).collect();
        }
        self.publish_compose(conv);
    }
}

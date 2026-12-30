use std::path::Path;

use sc_chat::{ChatError, ConvId, MediaKind};
use sc_chat_media::parked;
use sc_rpc::RpcError;
use uuid::Uuid;

use crate::attach::{ChatSkip, IMAGE_KINDS};
use crate::chat::Chat;
use crate::compose::closed;
use crate::error::rpc_error;

const SKIPPED_MAX: usize = 20;

pub(crate) fn sniff_image(bytes: &[u8]) -> bool {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A])
        || bytes.starts_with(&[0xFF, 0xD8, 0xFF])
        || bytes.starts_with(b"GIF87a")
        || bytes.starts_with(b"GIF89a")
        || bytes.starts_with(b"BM")
    {
        return true;
    }
    if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return true;
    }
    if bytes.len() >= 12 && &bytes[4..8] == b"ftyp" {
        let brand = &bytes[8..12];
        return matches!(
            brand,
            b"avif" | b"avis" | b"heic" | b"heix" | b"hevc" | b"mif1" | b"msf1"
        );
    }
    false
}

pub(crate) fn is_image_data(name: &str, bytes: &[u8]) -> bool {
    if sniff_image(bytes) {
        return true;
    }
    match Path::new(name).extension().and_then(|ext| ext.to_str()) {
        Some(ext) => IMAGE_KINDS
            .iter()
            .any(|kind| ext.eq_ignore_ascii_case(kind)),
        None => name.is_empty(),
    }
}

impl Chat {
    pub(crate) fn attach_skipped_clear(&self, conv: ConvId) {
        let changed = {
            let mut state = self.state();
            match state.threads.get_mut(&conv) {
                Some(thread) if !thread.compose.skipped.is_empty() => {
                    thread.compose.skipped.clear();
                    true
                }
                _ => false,
            }
        };
        if changed {
            self.publish_compose(conv);
        }
    }

    pub(crate) fn record_skipped(&self, conv: ConvId, skipped: &[ChatSkip], append: bool) {
        if skipped.is_empty() {
            return;
        }
        let changed = {
            let mut state = self.state();
            if let Some(thread) = state.threads.get_mut(&conv) {
                if !append {
                    thread.compose.skipped.clear();
                }
                thread.compose.skipped.extend(skipped.iter().cloned());
                if thread.compose.skipped.len() > SKIPPED_MAX {
                    let drop = thread.compose.skipped.len() - SKIPPED_MAX;
                    thread.compose.skipped.drain(0..drop);
                }
                true
            } else {
                false
            }
        };
        if changed {
            self.publish_compose(conv);
        }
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

    pub(crate) async fn recover_album(&self, conv: ConvId, opened: u64) {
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
            if thread.opened != opened || thread.compose.album.is_some() {
                return;
            }
            thread.compose.album = Some(album);
            thread.compose.attached = rows.iter().map(|row| row.id).collect();
        }
        self.publish_compose(conv);
    }
}

pub(crate) fn stops_batch(error: &ChatError) -> bool {
    matches!(
        error,
        ChatError::Store
            | ChatError::Crypto
            | ChatError::Internal
            | ChatError::Disabled
            | ChatError::MediaStarRequired
            | ChatError::MediaUploadsPaused
            | ChatError::QuotaExceeded { .. }
            | ChatError::RoomStarRequired
            | ChatError::NotMember
            | ChatError::Unavailable
    )
}

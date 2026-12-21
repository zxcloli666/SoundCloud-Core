use std::path::{Path, PathBuf};

use sc_chat::{ChatError, ConvId};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::attach::{ChatAttached, is_image_path};
use crate::attach_gate::AttachBlock;
use crate::chat::{Chat, State};
use crate::nav::ChatView;

const AUDIO_KINDS: [&str; 9] = [
    "mp3", "m4a", "mp4", "aac", "flac", "ogg", "oga", "opus", "wav",
];
const LIST_KINDS: [&str; 5] = ["txt", "csv", "tsv", "m3u", "m3u8"];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ChatDropLook {
    #[default]
    None,
    Open,
    Full,
    Locked,
    Closed,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ChatDrop {
    pub conv: Option<ConvId>,
    pub images: u32,
    pub other: u32,
    pub look: ChatDropLook,
    pub left: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ChatDropNoticeKind {
    Attached,
    GateBlocked,
    OutsideThread,
    NotAudio,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ChatDropNotice {
    pub kind: ChatDropNoticeKind,
    pub conv: Option<ConvId>,
    pub attached: ChatAttached,
    pub error: Option<ChatError>,
}

fn is_other_handler_path(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            AUDIO_KINDS.iter().any(|k| ext.eq_ignore_ascii_case(k))
                || LIST_KINDS.iter().any(|k| ext.eq_ignore_ascii_case(k))
        })
}

fn open_thread_conv(state: &State) -> Option<ConvId> {
    if state.nav.view != ChatView::Thread {
        return None;
    }
    let conv = state.nav.conv?;
    state.threads.contains_key(&conv).then_some(conv)
}

impl Chat {
    pub fn drag_enter(&self, paths: &[PathBuf]) {
        let images = paths.iter().filter(|path| is_image_path(path)).count() as u32;
        self.drag_enter_counts(images, (paths.len() as u32).saturating_sub(images));
    }

    pub fn drop_hover_names(&self, names: &[String]) {
        let images = names
            .iter()
            .filter(|name| is_image_path(Path::new(name)))
            .count() as u32;
        self.drag_enter_counts(images, (names.len() as u32).saturating_sub(images));
    }

    fn drag_enter_counts(&self, images: u32, other: u32) {
        if images == 0 {
            self.drag_leave();
            return;
        }
        let next = {
            let state = self.state();
            match open_thread_conv(&state) {
                None => ChatDrop {
                    conv: None,
                    images,
                    other,
                    look: ChatDropLook::None,
                    left: 0,
                },
                Some(conv) => {
                    let left = self.attach_left(&state, conv);
                    let look = match self.attach_block(&state, conv) {
                        Some(AttachBlock::NoMedia | AttachBlock::Closed) => ChatDropLook::None,
                        Some(AttachBlock::Star) => ChatDropLook::Locked,
                        Some(_) => ChatDropLook::Closed,
                        None if left == 0 => ChatDropLook::Full,
                        None => ChatDropLook::Open,
                    };
                    ChatDrop {
                        conv: Some(conv),
                        images,
                        other,
                        look,
                        left,
                    }
                }
            }
        };
        self.set_drop(next);
    }

    pub fn drag_leave(&self) {
        self.set_drop(ChatDrop::default());
    }

    pub async fn drop_paths(&self, paths: Vec<PathBuf>) -> Option<ChatDropNotice> {
        self.drag_leave();
        if !paths.iter().any(|path| is_image_path(path)) {
            return None;
        }
        let media = self.0.runtime.config().map(|config| config.media);
        let target = {
            let state = self.state();
            open_thread_conv(&state).map(|conv| (conv, self.attach_block(&state, conv)))
        };
        let notice = match (target, media) {
            (None, Some(_)) => ChatDropNotice {
                kind: ChatDropNoticeKind::OutsideThread,
                conv: None,
                attached: ChatAttached::default(),
                error: None,
            },
            (None, None) => ChatDropNotice {
                kind: ChatDropNoticeKind::NotAudio,
                conv: None,
                attached: ChatAttached::default(),
                error: None,
            },
            (Some((conv, _)), None) => ChatDropNotice {
                kind: ChatDropNoticeKind::NotAudio,
                conv: Some(conv),
                attached: ChatAttached::default(),
                error: None,
            },
            (Some((conv, Some(AttachBlock::NoMedia))), Some(_)) => ChatDropNotice {
                kind: ChatDropNoticeKind::NotAudio,
                conv: Some(conv),
                attached: ChatAttached::default(),
                error: None,
            },
            (Some((conv, Some(block))), Some(_)) => ChatDropNotice {
                kind: ChatDropNoticeKind::GateBlocked,
                conv: Some(conv),
                attached: ChatAttached::default(),
                error: Some(block.chat_error()),
            },
            (Some((conv, None)), Some(_)) => {
                let for_chat: Vec<PathBuf> = paths
                    .into_iter()
                    .filter(|path| is_image_path(path) || !is_other_handler_path(path))
                    .collect();
                match self.attach_paths_typed(conv, for_chat).await {
                    Ok(attached) => ChatDropNotice {
                        kind: ChatDropNoticeKind::Attached,
                        conv: Some(conv),
                        attached,
                        error: None,
                    },
                    Err(error) => ChatDropNotice {
                        kind: ChatDropNoticeKind::GateBlocked,
                        conv: Some(conv),
                        attached: ChatAttached::default(),
                        error: Some(error),
                    },
                }
            }
        };
        self.0.slices.drop_notice.emit(&notice);
        Some(notice)
    }

    pub(crate) fn clear_stale_drop(&self) {
        let stale = {
            let state = self.state();
            state.drop.look != ChatDropLook::None && open_thread_conv(&state) != state.drop.conv
        };
        if stale {
            self.drag_leave();
        }
    }

    pub(crate) fn republish_drop(&self) {
        if !self.drawing() {
            return;
        }
        let view = self.state().drop.clone();
        if self.0.slices.drop.read(|current| *current != view) {
            self.0.slices.drop.set(view);
        }
    }

    fn set_drop(&self, next: ChatDrop) {
        let changed = {
            let mut state = self.state();
            let changed = state.drop != next;
            if changed {
                state.drop = next.clone();
            }
            changed
        };
        if changed && self.drawing() {
            self.0.slices.drop.set(next);
        }
    }
}

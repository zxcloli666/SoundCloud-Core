use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use sc_chat::{ConvId, ConversationKind};
use tokio::sync::Notify;

use crate::{Inner, Runtime};

const REFRESH_MS: u64 = 30_000;
const RETRY_MS: u64 = 5_000;

#[derive(Default)]
pub(crate) struct PublicWatch {
    wanted: AtomicBool,
    focus: AtomicU64,
    changed: Notify,
}

impl PublicWatch {
    pub(crate) fn poke(&self) {
        self.changed.notify_one();
    }

    fn set(&self, on: bool) {
        if self.wanted.swap(on, Ordering::SeqCst) != on {
            self.poke();
        }
    }

    fn wanted(&self) -> bool {
        self.wanted.load(Ordering::SeqCst)
    }
}

impl Runtime {
    pub fn set_focus(&self, conversation_id: Option<ConvId>) {
        let inner = &self.inner;
        let Some(core) = inner.core() else {
            inner.public.focus.fetch_add(1, Ordering::SeqCst);
            inner.public.set(false);
            return;
        };
        core.sync.set_focus(conversation_id);
        let asked = inner.public.focus.fetch_add(1, Ordering::SeqCst) + 1;
        let inner = inner.clone();
        let Some(conversation_id) = conversation_id else {
            inner.public.set(false);
            return;
        };
        self.inner.spawn(async move {
            let store = core.store.clone();
            let public = inner
                .rt
                .spawn_blocking(move || store.conversation(conversation_id))
                .await
                .ok()
                .and_then(Result::ok)
                .flatten()
                .is_some_and(|summary| summary.kind == ConversationKind::Public);
            if inner.public.focus.load(Ordering::SeqCst) == asked {
                inner.public.set(public);
            }
        });
    }

    pub fn set_watching_tail(&self, conversation_id: Option<ConvId>) {
        if let Some(core) = self.inner.core() {
            core.sync.set_watching_tail(conversation_id);
        }
    }
}

impl Inner {
    pub(crate) async fn watch_public(self: Arc<Self>) {
        let mut active = false;
        loop {
            if self.core().is_none() {
                active = false;
            }
            let want = self.wants();
            if !want && !active {
                self.public.changed.notified().await;
                continue;
            }
            let sent = if want {
                self.api.public_watch().await
            } else {
                self.api.public_unwatch().await
            };
            if let Err(error) = &sent {
                tracing::info!(%error, "chat public watch was not told");
            }
            if sent.is_ok() {
                active = want;
                if !want {
                    continue;
                }
            }
            let pause = if sent.is_ok() { REFRESH_MS } else { RETRY_MS };
            let due = self.clock.sleep(pause);
            tokio::pin!(due);
            loop {
                tokio::select! {
                    () = &mut due => break,
                    () = self.public.changed.notified() => {
                        if self.wants() != want {
                            break;
                        }
                    }
                }
            }
        }
    }

    fn wants(&self) -> bool {
        self.core().is_some() && self.public.wanted() && self.visible.load(Ordering::Relaxed)
    }
}

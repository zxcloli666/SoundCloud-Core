use std::sync::{Arc, Weak};
use std::time::{SystemTime, UNIX_EPOCH};

use tokio::sync::Mutex;

use sc_api::{ApiError, Call};
use sc_rpc::RpcError;
use serde::de::IgnoredAny;

use crate::content::Content;
use crate::load::segment;
use crate::lyrics::{Inner, Lyrics};
use crate::own::{OwnInput, Pending};
use crate::view::LyricsNotice;
use crate::wire::Wire;

const REFUSED: [u16; 4] = [400, 409, 413, 422];

impl Lyrics {
    pub(crate) fn pending_own(&self, urn: &str) -> Option<Pending> {
        let user = self.user()?;
        self.0.own.read(|doc| doc.find(&user, urn).cloned())
    }

    pub fn save_own(&self, urn: &str, input: OwnInput) -> Result<(), RpcError> {
        let filled =
            |text: &Option<String>| text.as_deref().is_some_and(|text| !text.trim().is_empty());
        if !filled(&input.plain_text) && !filled(&input.synced_lrc) && !filled(&input.synced_words)
        {
            return Err(RpcError::new("empty", "there is no text to save"));
        }
        let Some(user) = self.user() else {
            return Err(RpcError::new("signed_out", "sign in to save lyrics"));
        };
        let entry = Pending {
            user,
            urn: urn.to_owned(),
            input,
            at: self.next_at(),
        };
        self.0.own.update(|doc| doc.keep(entry.clone()));
        self.show(urn, Content::local_own(&entry.input, true));
        let weak = self.weak();
        self.0
            .runtime
            .spawn(async move { deliver_weak(weak, entry).await });
        Ok(())
    }

    fn turn(&self, urn: &str) -> Arc<Mutex<()>> {
        self.state()
            .turns
            .entry(urn.to_owned())
            .or_default()
            .lock
            .clone()
    }

    fn round(&self, urn: &str) -> u64 {
        self.state().turns.get(urn).map_or(0, |turn| turn.round)
    }

    fn release(&self, urn: &str, lock: Arc<Mutex<()>>) {
        let mut state = self.state();
        if Arc::strong_count(&lock) == 2 {
            state.turns.remove(urn);
        }
    }

    pub async fn remove_own(&self, urn: &str) -> Result<(), RpcError> {
        let lock = self.turn(urn);
        let waiting = self.pending_own(urn);
        if let Some(waiting) = &waiting {
            self.0.own.update(|doc| doc.drop_entry(waiting));
            self.show(urn, Content::local_own(&waiting.input, false));
        }
        if let Some(turn) = self.state().turns.get_mut(urn) {
            turn.round += 1;
        }
        let result = {
            let _turn = lock.lock().await;
            self.delete_own(urn, waiting).await
        };
        self.release(urn, lock);
        result
    }

    async fn delete_own(&self, urn: &str, waiting: Option<Pending>) -> Result<(), RpcError> {
        let call = Call::delete(format!("/lyrics/{}/own", segment(urn)));
        match self.0.api.call::<Option<IgnoredAny>>(call).await {
            Ok(_) => {
                self.invalidate(urn);
                self.wake();
                Ok(())
            }
            Err(error) => {
                if let Some(waiting) = waiting {
                    self.0.own.update(|doc| doc.keep(waiting.clone()));
                    self.show(urn, Content::local_own(&waiting.input, true));
                }
                self.0.notice.emit(&LyricsNotice::ResetFailed {
                    urn: urn.to_owned(),
                });
                Err(RpcError::new("failed", error.to_string()))
            }
        }
    }

    pub async fn flush_own(&self) {
        flush_own_weak(self.weak()).await;
    }

    pub(crate) fn flush_soon(&self) {
        let weak = self.weak();
        self.0.runtime.spawn(async move {
            flush_own_weak(weak).await;
        });
    }

    fn retry_own_later(&self) {
        {
            let mut state = self.state();
            if state.retrying {
                return;
            }
            state.retrying = true;
        }
        let weak = self.weak();
        let wait = self.0.timing.own_retry;
        self.0.runtime.spawn(async move {
            tokio::time::sleep(wait).await;
            {
                let Some(inner) = weak.upgrade() else {
                    return;
                };
                Lyrics(inner).state().retrying = false;
            }
            flush_own_weak(weak).await;
        });
    }

    fn next_at(&self) -> u64 {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_millis() as u64);
        let mut state = self.state();
        state.last_at = now.max(state.last_at + 1);
        state.last_at
    }
}

async fn flush_own_weak(weak: Weak<Inner>) {
    let entries = {
        let Some(inner) = weak.upgrade() else {
            return;
        };
        let lyrics = Lyrics(inner);
        let Some(user) = lyrics.user() else {
            return;
        };
        if !lyrics.0.api.hosts().borrow().reachable {
            return;
        }
        {
            let mut state = lyrics.state();
            if state.flushing {
                return;
            }
            state.flushing = true;
        }
        lyrics.0.own.read(|doc| doc.of_user(&user))
    };
    let mut failed = false;
    for entry in entries {
        if send_weak(&weak, &entry).await.is_err() {
            failed = true;
        }
    }
    let Some(inner) = weak.upgrade() else {
        return;
    };
    let lyrics = Lyrics(inner);
    lyrics.state().flushing = false;
    if failed {
        lyrics.retry_own_later();
    }
}

async fn deliver_weak(weak: Weak<Inner>, entry: Pending) {
    if send_weak(&weak, &entry).await.is_ok() {
        return;
    }
    let Some(inner) = weak.upgrade() else {
        return;
    };
    let lyrics = Lyrics(inner);
    if let Some(waiting) = lyrics.pending_own(&entry.urn) {
        lyrics.show(&entry.urn, Content::local_own(&waiting.input, true));
    }
    lyrics.retry_own_later();
}

async fn send_weak(weak: &Weak<Inner>, entry: &Pending) -> Result<(), ApiError> {
    let lock = {
        let Some(inner) = weak.upgrade() else {
            return Ok(());
        };
        Lyrics(inner).turn(&entry.urn)
    };
    let result = {
        let _turn = lock.lock().await;
        send_turn_weak(weak, entry).await
    };
    if let Some(inner) = weak.upgrade() {
        Lyrics(inner).release(&entry.urn, lock);
    }
    result
}

async fn send_turn_weak(weak: &Weak<Inner>, entry: &Pending) -> Result<(), ApiError> {
    let (round, api) = {
        let Some(inner) = weak.upgrade() else {
            return Ok(());
        };
        let lyrics = Lyrics(inner);
        let waiting = lyrics.0.own.read(|doc| {
            doc.pending.iter().any(|known| {
                known.user == entry.user && known.urn == entry.urn && known.at == entry.at
            })
        });
        if !waiting {
            return Ok(());
        }
        (lyrics.round(&entry.urn), lyrics.0.api.clone())
    };
    let call = Call::put(format!("/lyrics/{}/own", segment(&entry.urn))).json(&entry.input);
    let answer = api.call::<Option<Wire>>(call).await;
    let Some(inner) = weak.upgrade() else {
        return Ok(());
    };
    let lyrics = Lyrics(inner);
    match answer {
        Ok(saved) => {
            lyrics.0.own.update(|doc| doc.drop_entry(entry));
            if lyrics.round(&entry.urn) == round && lyrics.pending_own(&entry.urn).is_none() {
                let content =
                    saved.map_or_else(Content::none, |wire| Content::from_wire(wire, false));
                lyrics.show(&entry.urn, content);
            }
            Ok(())
        }
        Err(error)
            if error
                .status()
                .is_some_and(|status| REFUSED.contains(&status)) =>
        {
            lyrics.0.own.update(|doc| doc.drop_entry(entry));
            lyrics.0.notice.emit(&LyricsNotice::SaveRefused {
                urn: entry.urn.clone(),
            });
            lyrics.invalidate(&entry.urn);
            Ok(())
        }
        Err(error) => Err(error),
    }
}

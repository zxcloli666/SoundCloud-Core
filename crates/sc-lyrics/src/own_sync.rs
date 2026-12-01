use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use tokio::sync::Mutex;

use sc_api::{ApiError, Call};
use sc_rpc::RpcError;
use serde::de::IgnoredAny;

use crate::content::Content;
use crate::load::segment;
use crate::lyrics::Lyrics;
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
        if !filled(&input.plain_text) && !filled(&input.synced_lrc) {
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
        let lyrics = self.clone();
        self.0
            .runtime
            .spawn(async move { lyrics.deliver(entry).await });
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
        let Some(user) = self.user() else {
            return;
        };
        if !self.0.api.hosts().borrow().reachable {
            return;
        }
        {
            let mut state = self.state();
            if state.flushing {
                return;
            }
            state.flushing = true;
        }
        let mut failed = false;
        for entry in self.0.own.read(|doc| doc.of_user(&user)) {
            if self.send(&entry).await.is_err() {
                failed = true;
            }
        }
        self.state().flushing = false;
        if failed {
            self.retry_own_later();
        }
    }

    pub(crate) fn flush_soon(&self) {
        let lyrics = self.clone();
        self.0
            .runtime
            .spawn(async move { lyrics.flush_own().await });
    }

    fn retry_own_later(&self) {
        {
            let mut state = self.state();
            if state.retrying {
                return;
            }
            state.retrying = true;
        }
        let lyrics = self.clone();
        self.0.runtime.spawn(async move {
            tokio::time::sleep(lyrics.0.timing.own_retry).await;
            lyrics.state().retrying = false;
            lyrics.flush_own().await;
        });
    }

    async fn deliver(&self, entry: Pending) {
        if self.send(&entry).await.is_ok() {
            return;
        }
        if let Some(waiting) = self.pending_own(&entry.urn) {
            self.show(&entry.urn, Content::local_own(&waiting.input, true));
        }
        self.retry_own_later();
    }

    async fn send(&self, entry: &Pending) -> Result<(), ApiError> {
        let lock = self.turn(&entry.urn);
        let result = {
            let _turn = lock.lock().await;
            self.send_turn(entry).await
        };
        self.release(&entry.urn, lock);
        result
    }

    async fn send_turn(&self, entry: &Pending) -> Result<(), ApiError> {
        let waiting = self.0.own.read(|doc| {
            doc.pending.iter().any(|known| {
                known.user == entry.user && known.urn == entry.urn && known.at == entry.at
            })
        });
        if !waiting {
            return Ok(());
        }
        let round = self.round(&entry.urn);
        let call = Call::put(format!("/lyrics/{}/own", segment(&entry.urn))).json(&entry.input);
        match self.0.api.call::<Option<Wire>>(call).await {
            Ok(saved) => {
                self.0.own.update(|doc| doc.drop_entry(entry));
                if self.round(&entry.urn) == round && self.pending_own(&entry.urn).is_none() {
                    let content =
                        saved.map_or_else(Content::none, |wire| Content::from_wire(wire, false));
                    self.show(&entry.urn, content);
                }
                Ok(())
            }
            Err(error)
                if error
                    .status()
                    .is_some_and(|status| REFUSED.contains(&status)) =>
            {
                self.0.own.update(|doc| doc.drop_entry(entry));
                self.0.notice.emit(&LyricsNotice::SaveRefused {
                    urn: entry.urn.clone(),
                });
                self.invalidate(&entry.urn);
                Ok(())
            }
            Err(error) => Err(error),
        }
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

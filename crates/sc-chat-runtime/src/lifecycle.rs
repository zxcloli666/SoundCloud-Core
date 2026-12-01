use std::sync::{Arc, PoisonError};

use sc_chat::ChatPhase;

use crate::halt::Halt;
use crate::retry::{FLOOR_MS, jitter};
use crate::session::Seen;
use crate::{Inner, Keys};

const OFF_RECHECK_MS: u64 = 3_600_000;
const OFF_SPREAD_MS: u64 = 600_000;

impl Inner {
    pub(crate) async fn run(self: Arc<Self>) {
        let mut failures = 0;
        loop {
            drop(self.lifecycle.lock().await);
            let (generation, seen) = self.begin();
            let halt = match self.bring_up(&seen, &mut failures).await {
                Ok(core) => {
                    failures = 0;
                    self.drive(core, generation).await
                }
                Err(halt) => halt,
            };
            self.settle(halt, generation, &seen).await;
        }
    }

    fn begin(&self) -> (u64, Seen) {
        let mut turn = self.turn.lock().unwrap_or_else(PoisonError::into_inner);
        let seen = self.session.seen();
        *turn = Some(seen.clone());
        (self.signals.generation(), seen)
    }

    pub(crate) fn follow(&self) {
        let turn = self.turn.lock().unwrap_or_else(PoisonError::into_inner);
        if turn.as_ref() != Some(&self.session.seen()) {
            self.signals.restart();
        }
    }

    async fn settle(&self, halt: Halt, generation: u64, seen: &Seen) {
        self.signals.forget_retry();
        match halt {
            Halt::Restart => {}
            Halt::Retry(pause) => {
                self.status.update(|status| {
                    status.chat.online = false;
                    if status.chat.phase == ChatPhase::KeychainUnavailable {
                        status.chat.phase = ChatPhase::Starting;
                    }
                });
                self.wait_turn(pause, generation).await;
            }
            Halt::Wait(phase, pause) => {
                self.status.update(|status| {
                    status.chat.phase = phase;
                    status.chat.online = false;
                });
                let floor = pause.min(FLOOR_MS);
                self.wait_turn(floor, generation).await;
                self.signals
                    .retried_or(self.wait_turn(pause - floor, generation))
                    .await;
            }
            Halt::Phase(phase) => self.park(phase, generation, seen).await,
        }
    }

    async fn park(&self, phase: ChatPhase, generation: u64, seen: &Seen) {
        let generation = match phase {
            ChatPhase::KeychainDenied | ChatPhase::Revoked | ChatPhase::BoundOther => {
                self.answered(generation, seen)
            }
            _ => generation,
        };
        if phase == ChatPhase::KeychainDenied && !self.vault.denied() {
            return;
        }
        if signed_out(phase) {
            self.forget_user();
        }
        tracing::info!(?phase, "chat parked");
        self.status.update(|status| {
            status.chat.phase = phase;
            status.chat.online = false;
        });
        let generation = match phase {
            ChatPhase::Revoked => {
                let _ = self.wipe(Keys::Wipe).await;
                generation + 1
            }
            ChatPhase::BoundOther => {
                let _ = self.log_out().await;
                generation + 1
            }
            _ => generation,
        };
        match phase {
            ChatPhase::Off => {
                let recheck = OFF_RECHECK_MS + jitter(OFF_SPREAD_MS);
                self.wait_turn(recheck, generation).await;
            }
            ChatPhase::KeychainDenied => {
                self.signals
                    .retried_or(self.signals.restarted(generation))
                    .await;
            }
            _ => self.signals.restarted(generation).await,
        }
    }

    fn answered(&self, generation: u64, seen: &Seen) -> u64 {
        if self.session.seen() == *seen {
            self.signals.generation()
        } else {
            generation
        }
    }

    async fn wait_turn(&self, pause_ms: u64, generation: u64) {
        if pause_ms == 0 {
            return;
        }
        tokio::select! {
            () = self.clock.sleep(pause_ms) => {}
            () = self.signals.restarted(generation) => {}
            () = self.refused() => {}
        }
    }

    pub(crate) async fn pause(&self, pause_ms: u64, generation: u64) {
        if pause_ms == 0 {
            return;
        }
        tokio::select! {
            () = self.clock.sleep(pause_ms) => {}
            () = self.signals.restarted(generation) => {}
        }
    }
}

pub(crate) fn signed_out(phase: ChatPhase) -> bool {
    matches!(
        phase,
        ChatPhase::SignedOut | ChatPhase::Unbound | ChatPhase::BoundOther | ChatPhase::Revoked
    )
}

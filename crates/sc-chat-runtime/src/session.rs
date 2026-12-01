use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};

use sc_chat::ChatPhase;
use tokio::sync::watch;

pub(crate) const SIGNED_OUT: &str = "signed-out";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AuthMove {
    Stay,
    Restart,
    DropDevice,
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Seen {
    pub(crate) token: Option<String>,
    logged_out: bool,
    wipes: u64,
}

pub(crate) struct Session {
    token: watch::Receiver<Option<String>>,
    last: Mutex<Option<String>>,
    logged_out: AtomicBool,
    wipes: AtomicU64,
    marker: PathBuf,
}

impl Session {
    pub(crate) fn stored_in(dir: &Path, token: watch::Receiver<Option<String>>) -> Self {
        let marker = dir.join(SIGNED_OUT);
        let last = token.borrow().clone();
        Self {
            token,
            last: Mutex::new(last),
            logged_out: AtomicBool::new(marker.exists()),
            wipes: AtomicU64::new(0),
            marker,
        }
    }

    pub(crate) fn seen(&self) -> Seen {
        Seen {
            token: self.token.borrow().clone(),
            logged_out: self.logged_out(),
            wipes: self.wipes.load(Ordering::Acquire),
        }
    }

    pub(crate) fn token(&self) -> Option<String> {
        self.token.borrow().clone()
    }

    pub(crate) fn moved(&self, token: Option<&str>) -> (bool, bool) {
        let mut last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        let was_signed_in = last.is_some();
        let changed = last.as_deref() != token;
        *last = token.map(str::to_owned);
        (was_signed_in, changed)
    }

    pub(crate) fn log_out(&self) {
        self.logged_out.store(true, Ordering::Release);
        let written = self
            .marker
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(&self.marker, []));
        if let Err(error) = written {
            tracing::warn!(%error, "chat sign-out marker was not written");
        }
    }

    pub(crate) fn log_in(&self) {
        self.logged_out.store(false, Ordering::Release);
        match std::fs::remove_file(&self.marker) {
            Err(error) if error.kind() != ErrorKind::NotFound => {
                tracing::warn!(%error, "chat sign-out marker was not removed");
            }
            _ => {}
        }
    }

    pub(crate) fn logged_out(&self) -> bool {
        self.logged_out.load(Ordering::Acquire)
    }

    pub(crate) fn wiped(&self) {
        self.wipes.fetch_add(1, Ordering::AcqRel);
    }
}

pub(crate) fn auth_move(
    was_signed_in: bool,
    signed_in: bool,
    changed: bool,
    phase: ChatPhase,
) -> AuthMove {
    if was_signed_in && !signed_in {
        return AuthMove::DropDevice;
    }
    let stuck = matches!(
        phase,
        ChatPhase::Unbound | ChatPhase::BoundOther | ChatPhase::Revoked
    );
    if changed || (signed_in && stuck) {
        AuthMove::Restart
    } else {
        AuthMove::Stay
    }
}

#[cfg(test)]
#[path = "session_tests.rs"]
mod tests;

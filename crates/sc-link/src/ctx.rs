use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use sc_app::{Opener, Slice};
use sc_auth::Auth;
use serde::Serialize;
use tokio::runtime::Handle;

use crate::channel::Channel;
use crate::clock::Clock;

#[derive(Clone)]
pub(crate) struct Ctx {
    pub auth: Auth,
    pub channel: Channel,
    pub opener: Arc<dyn Opener>,
    pub clock: Arc<dyn Clock>,
    pub runtime: Handle,
}

pub(crate) fn publish<T: Clone + PartialEq + Serialize>(slice: &Slice<T>, value: &T) {
    if slice.read(|shown| shown != value) {
        slice.set(value.clone());
    }
}

pub(crate) fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

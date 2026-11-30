use std::marker::PhantomData;
use std::sync::Arc;

use sc_rpc::EventMsg;
use serde::Serialize;

use crate::bus::{Bus, Change};

pub struct Event<T> {
    name: Arc<str>,
    bus: Bus,
    payload: PhantomData<fn(&T)>,
}

impl<T: Serialize> Event<T> {
    pub(crate) fn new(name: &str, bus: Bus) -> Self {
        Self {
            name: name.into(),
            bus,
            payload: PhantomData,
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn emit(&self, payload: &T) {
        let payload = serde_json::to_value(payload).expect("event payload serializes to json");
        self.bus.send(Change::Event(EventMsg {
            name: self.name.clone(),
            payload: Arc::new(payload),
        }));
    }
}

impl<T> Clone for Event<T> {
    fn clone(&self) -> Self {
        Self {
            name: self.name.clone(),
            bus: self.bus.clone(),
            payload: PhantomData,
        }
    }
}

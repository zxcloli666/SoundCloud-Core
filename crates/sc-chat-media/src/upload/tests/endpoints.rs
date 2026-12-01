use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};

use sc_chat::Millis;
use sc_net::{Edge, Hop, Tier};

use super::rig::{Rig, pro};
use crate::download::Downloads;
use crate::testing::gate::Gate;
use crate::testing::http::{self, Reply};
use crate::wire::{Routes, Wire};

impl Rig {
    pub fn downloads_via(&self, origin: String) -> Arc<Downloads> {
        let nowhere: Routes = Arc::new(|_| Vec::new());
        let gets: Routes = Arc::new(move |_| {
            vec![Hop {
                url: origin.clone(),
                tier: Tier::Relay,
                origin: String::new(),
            }]
        });
        let http = sc_net::wreq::Client::builder().no_proxy().build().unwrap();
        let wire = Wire::routed(Edge::default(), pro(), http, nowhere, gets);
        Arc::new(Downloads::new(
            self.uploads.api.clone(),
            self.chat.clone(),
            self.cache.clone(),
            wire,
        ))
    }

    pub fn answering(&self, status: u16, jump: Millis) -> (String, Arc<AtomicUsize>) {
        let (url, hits, _) = self.endpoint(status, jump, None);
        (url, hits)
    }

    pub fn hanging(&self, status: u16) -> (String, Arc<AtomicUsize>, Gate) {
        let gate = Gate::closed();
        let (url, hits, _) = self.endpoint(status, 0, Some(gate.clone()));
        (url, hits, gate)
    }

    fn endpoint(
        &self,
        status: u16,
        jump: Millis,
        gate: Option<Gate>,
    ) -> (String, Arc<AtomicUsize>, Arc<AtomicI64>) {
        let (clock, pulse) = (self.clock.clone(), self.pulse.clone());
        let hits = Arc::new(AtomicUsize::new(0));
        let jump = Arc::new(AtomicI64::new(jump));
        let (counted, jumped) = (hits.clone(), jump.clone());
        let url = http::serve(move |_| {
            let (clock, pulse, counted, jumped) = (
                clock.clone(),
                pulse.clone(),
                counted.clone(),
                jumped.clone(),
            );
            let gate = gate.clone();
            async move {
                counted.fetch_add(1, Ordering::SeqCst);
                clock.advance(jumped.swap(0, Ordering::SeqCst) as u64);
                pulse.send_modify(|pulses| *pulses += 1);
                if let Some(gate) = gate {
                    gate.pass().await;
                }
                Reply::status(status)
            }
        });
        (url, hits, jump)
    }
}

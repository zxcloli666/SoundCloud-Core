use std::collections::HashMap;
use std::future::Future;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use tokio::task::AbortHandle;

use super::Net;
use crate::edge::{self, Hop, Key};
use crate::fetch::{self, FetchRequest, FetchResponse, NetKind};

pub(super) type InflightMap = Arc<Mutex<HashMap<u32, (u64, AbortHandle)>>>;

struct InflightGuard {
    map: InflightMap,
    id: u32,
    seq: u64,
    abort: AbortHandle,
}

impl Drop for InflightGuard {
    fn drop(&mut self) {
        self.abort.abort();
        let mut map = self.map.lock().unwrap_or_else(|poison| poison.into_inner());
        if map.get(&self.id).is_some_and(|(seq, _)| *seq == self.seq) {
            map.remove(&self.id);
        }
    }
}

impl Net {
    pub async fn fetch(&self, request: FetchRequest) -> FetchResponse {
        if request.route.is_some() || edge::carried(&request.url).is_some() {
            return self.fetch_hop(request).await;
        }
        match edge::key_of(&request.url) {
            Key::Foreign => self.fetch_hop(request).await,
            Key::Unknown(_) | Key::Service(_) => {
                let hops = self.0.edge.plan(&request.url);
                self.run_hops(hops, request).await
            }
        }
    }

    pub async fn fetch_framed(&self, request: FetchRequest) -> Vec<u8> {
        self.fetch(request).await.to_frame()
    }

    pub async fn fetch_hop(&self, request: FetchRequest) -> FetchResponse {
        let id = request.id;
        let pooled = self.client().clone();
        let fresh = self.0.one_shot.clone();
        let pro = self.0.pro.clone();
        let tracer = self.0.tracer.clone();
        let dns = self.0.dns.clone();
        let pace = self.0.pace.clone();
        self.run_cancellable(id, async move {
            let (head, body) =
                fetch::perform(&pooled, &fresh, &pro, &tracer, &dns, &pace, request).await;
            FetchResponse { head, body }
        })
        .await
    }

    pub(crate) async fn run_hops(&self, hops: Vec<Hop>, request: FetchRequest) -> FetchResponse {
        let id = request.id;
        let quick = self.0.quick.clone();
        let patient = self.0.patient.clone();
        let fresh = self.0.one_shot.clone();
        let pro = self.0.pro.clone();
        let edge = self.0.edge.clone();
        let tracer = self.0.tracer.clone();
        let dns = self.0.dns.clone();
        let pace = self.0.pace.clone();
        self.run_cancellable(id, async move {
            fetch::perform_routed(
                &quick, &patient, &fresh, &pro, &edge, &tracer, &dns, &pace, hops, request,
            )
            .await
        })
        .await
    }

    async fn run_cancellable<F>(&self, id: u32, work: F) -> FetchResponse
    where
        F: Future<Output = FetchResponse> + Send + 'static,
    {
        let task = tokio::spawn(work);
        let abort = task.abort_handle();
        let seq = self.0.next_seq.fetch_add(1, Ordering::Relaxed);
        {
            let mut map = self
                .0
                .inflight
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            map.insert(id, (seq, abort.clone()));
        }
        let guard = InflightGuard {
            map: self.0.inflight.clone(),
            id,
            seq,
            abort,
        };
        let done = task.await;
        drop(guard);
        done.unwrap_or_else(|_| FetchResponse::failed(NetKind::Aborted, "aborted"))
    }

    pub fn cancel(&self, id: u32) {
        let entry = self
            .0
            .inflight
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .remove(&id);
        if let Some((_, handle)) = entry {
            handle.abort();
        }
    }
}

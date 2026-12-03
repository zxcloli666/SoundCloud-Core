use std::sync::{Arc, Weak};

use crate::error::ClientError;
use crate::offer::PayOffer;
use crate::offer::PayOfferSlice;
use crate::peaks::Peaks;
use crate::publish::set_if_changed;
use crate::state::{Inner, Pay};
use crate::types::PayIntent;

impl Pay {
    pub(crate) async fn refresh_offer_weak(weak: Weak<Inner>) {
        let (account, seq, client) = {
            let Some(inner) = weak.upgrade() else {
                return;
            };
            let pay = Pay(inner, None);
            if !pay.0.auth.logged_in() {
                return;
            }
            if pay.0.auth.premium() {
                pay.lock().moments.offer = None;
                pay.publish_offer();
                return;
            }
            let account = pay.account();
            let seq = {
                let mut st = pay.lock();
                if st.moments.offer_inflight {
                    return;
                }
                st.moments.offer_inflight = true;
                st.moments.offer_seq
            };
            (account, seq, pay.0.client.clone())
        };
        let result = client.offer().await;
        let Some(inner) = weak.upgrade() else {
            return;
        };
        Pay(inner, None).apply_offer(account, seq, result);
    }

    pub async fn refresh_offer(&self) {
        if !self.0.auth.logged_in() {
            return;
        }
        if self.0.auth.premium() {
            self.lock().moments.offer = None;
            self.publish_offer();
            return;
        }
        let account = self.account();
        let seq = {
            let mut st = self.lock();
            if st.moments.offer_inflight {
                return;
            }
            st.moments.offer_inflight = true;
            st.moments.offer_seq
        };
        let result = self.0.client.offer().await;
        self.apply_offer(account, seq, result);
    }

    fn apply_offer(
        &self,
        account: u64,
        seq: u64,
        result: Result<crate::offer::OfferPayload, ClientError>,
    ) {
        let now_ms = self.0.clock.now_ms();
        {
            let Some(mut st) = self.lock_for(account) else {
                return;
            };
            st.moments.offer_inflight = false;
            if st.moments.offer_seq != seq {
                return;
            }
            match result {
                Ok(payload) => st.moments.offer = payload.offer,
                Err(ClientError::Shape | ClientError::Status { status: 404, .. }) => {
                    st.moments.offer = None;
                }
                Err(_) => return,
            }
            st.moments.offer_at_ms = Some(now_ms);
        }
        self.publish_offer();
    }

    pub(crate) fn effective_offer(&self) -> Option<PayOffer> {
        let now = self.0.clock.now_secs();
        let premium = self.0.auth.premium();
        self.lock()
            .moments
            .offer
            .clone()
            .filter(|offer| !premium && !offer.expired(now))
    }

    pub(crate) fn publish_offer(&self) {
        let now = self.0.clock.now_secs();
        let premium = self.0.auth.premium();
        let (now_ms, live) = (self.0.clock.now_ms(), self.live_player());
        let tz_offset = self.tz();
        {
            let mut st = self.lock();
            let offer = st
                .moments
                .offer
                .clone()
                .filter(|offer| !premium && !offer.expired(now));
            st.offer = offer.as_ref().map(PayOffer::terms);
            match (&offer, st.moments.peaks.is_some()) {
                (Some(_), false) => {
                    st.moments.peaks = Some(Peaks::new(live.0, live.1, now_ms));
                }
                (None, true) => {
                    st.moments.peaks = None;
                    st.moments.peak = false;
                }
                _ => {}
            }
            let view = offer.map(|offer| offer.view(now, tz_offset));
            set_if_changed(&self.0.slices.offer, PayOfferSlice { offer: view });
        }
        self.publish_chooser();
        self.publish_moment();
    }

    pub async fn offer_dismiss(&self, id: &str) {
        {
            let mut st = self.lock();
            st.moments.offer = None;
            st.moments.offer_seq += 1;
            st.moments.peak = false;
        }
        self.publish_offer();
        if let Err(error) = self.0.client.offer_dismiss(id).await {
            tracing::warn!(?error, "[Pay] offer dismiss was not saved");
        }
    }

    pub async fn offer_take(&self, id: &str) {
        self.lock().moments.peak = false;
        self.publish_moment();
        self.open_page(Some(PayIntent::Buy), None, Some(id.to_string()))
            .await;
    }

    pub(crate) fn ask_offer_shown(&self, id: String) {
        let account = self.account();
        {
            let mut st = self.lock();
            if !st.moments.shown_asked.insert(id.clone()) {
                return;
            }
        }
        let weak = Arc::downgrade(&self.0);
        let client = self.0.client.clone();
        self.0.runtime.spawn(async move {
            let result = client.offer_shown(&id).await;
            let Some(inner) = weak.upgrade() else {
                return;
            };
            let pay = Pay(inner, None);
            match result {
                Ok(payload) => {
                    let Some(mut st) = pay.lock_for(account) else {
                        return;
                    };
                    st.moments.offer = payload.offer;
                    st.moments.offer_seq += 1;
                    drop(st);
                    pay.publish_offer();
                }
                Err(error) => {
                    tracing::warn!(?error, "[Pay] offer start was not saved");
                    if let Some(mut st) = pay.lock_for(account) {
                        st.moments.shown_asked.remove(&id);
                    }
                }
            }
        });
    }
}

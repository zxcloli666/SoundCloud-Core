use std::sync::Arc;

use sc_app::Event;

use crate::clock::Clock;
use crate::inbox::Inbox;
use crate::intent::{LinkIntent, parse_intent};
use crate::login::Login;
use crate::parse::{AuthCallback, Error};
use crate::phone::{Mobile, Phone};
use crate::provider::ProviderAuth;
use crate::qr::{Approve, Qr};

#[derive(Clone)]
pub struct Link(Arc<Inner>);

struct Inner {
    login: Login,
    provider: ProviderAuth,
    qr: Qr,
    approve: Approve,
    phone: Phone,
    mobile: Mobile,
    inbox: Inbox,
    clock: Arc<dyn Clock>,
    opened: Event<LinkIntent>,
}

impl Link {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        login: Login,
        provider: ProviderAuth,
        qr: Qr,
        approve: Approve,
        phone: Phone,
        mobile: Mobile,
        inbox: Inbox,
        clock: Arc<dyn Clock>,
        opened: Event<LinkIntent>,
    ) -> Self {
        Self(Arc::new(Inner {
            login,
            provider,
            qr,
            approve,
            phone,
            mobile,
            inbox,
            clock,
            opened,
        }))
    }

    pub fn login(&self) -> &Login {
        &self.0.login
    }

    pub fn provider(&self) -> &ProviderAuth {
        &self.0.provider
    }

    pub fn qr(&self) -> &Qr {
        &self.0.qr
    }

    pub fn approve(&self) -> &Approve {
        &self.0.approve
    }

    pub fn phone(&self) -> &Phone {
        &self.0.phone
    }

    pub fn mobile(&self) -> &Mobile {
        &self.0.mobile
    }

    pub fn incoming(&self, raw: &str) -> Result<Option<LinkIntent>, Error> {
        let intent = parse_intent(raw)?;
        let inner = &self.0;
        if !inner.inbox.fresh(&intent.key()) {
            return Ok(None);
        }
        let now = inner.clock.now_ms();
        match &intent {
            LinkIntent::Auth { code, state } => {
                let callback = AuthCallback {
                    code: code.clone(),
                    state: state.clone(),
                };
                if inner.phone.wants_callback() {
                    inner.phone.offer(callback);
                    return Ok(Some(intent));
                }
                inner.inbox.keep_auth(callback, now);
            }
            LinkIntent::Qr { token, mode } => inner.approve.stage(token.clone(), *mode),
            LinkIntent::Invite { .. } | LinkIntent::Resolve { .. } | LinkIntent::Ref { .. } => {
                inner.inbox.keep_open(intent.clone(), now);
            }
        }
        inner.opened.emit(&intent);
        Ok(Some(intent))
    }

    pub fn take_pending(&self) -> Option<LinkIntent> {
        self.0.inbox.take_open(self.0.clock.now_ms())
    }
}

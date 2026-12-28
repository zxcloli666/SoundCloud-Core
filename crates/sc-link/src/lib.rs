mod channel;
mod clock;
mod ctx;
mod fail;
mod inbox;
mod intent;
mod link;
mod login;
mod parse;
mod phone;
mod provider;
mod provider_channel;
mod qr;
mod rpc;
mod sealed;
#[cfg(feature = "testing")]
pub mod testing;
mod texts;

use std::sync::Arc;

use sc_api::Api;
use sc_app::Builder;
use sc_auth::{Auth, AuthChange};
use sc_store::Store;
use tokio::sync::broadcast::error::RecvError;

pub use clock::{Clock, SystemClock};
pub use fail::KeychainReason;
pub use intent::{LinkIntent, parse_intent};
pub use link::Link;
pub use login::{Login, LoginError, LoginErrorKind, LoginPhase, LoginStage, LoginStart, LoginView};
pub use parse::{AuthCallback, Error, parse_auth};
pub use phone::{
    Mobile, MobileView, Phone, PhoneAccount, PhoneDone, PhonePhase, PhoneView, UqAccess,
};
pub use provider::{
    CompleteMergeArgs, CompleteMergeView, ConflictPreviewView, EnabledProvidersView,
    MergePreviewView, ProviderAuth, ProviderAuthView, ProviderPhase, ResolveConflictArgs,
    ResolveConflictView, StartProviderArgs,
};
pub use qr::{
    Approve, ApproveError, ApproveErrorKind, ApproveStatus, ApproveView, Qr, QrError, QrErrorKind,
    QrMatrix, QrMode, QrStatus, QrView,
};
pub use rpc::{LinkText, QrStart, UqChoice};
pub use sealed::Sealed;

pub const LOGIN_KEY: &str = "login.state";
pub const PROVIDER_KEY: &str = "login.provider";
pub const ENABLED_PROVIDERS_KEY: &str = "login.providers";
pub const QR_KEY: &str = "link.qr";
pub const APPROVE_KEY: &str = "link.approve";
pub const PHONE_KEY: &str = "link.phone";
pub const MOBILE_KEY: &str = "link.mobile";
pub const OPEN_EVENT: &str = "link.open";
pub const PHONE_DONE_EVENT: &str = "link.phone_done";

pub fn register(
    app: &mut Builder,
    store: &Store,
    api: &Api,
    auth: &Auth,
    sealed: Option<Arc<dyn Sealed>>,
) -> Result<Link, sc_store::Error> {
    register_with_clock(app, store, api, auth, sealed, Arc::new(SystemClock))
}

pub fn register_with_clock(
    app: &mut Builder,
    store: &Store,
    api: &Api,
    auth: &Auth,
    sealed: Option<Arc<dyn Sealed>>,
    clock: Arc<dyn Clock>,
) -> Result<Link, sc_store::Error> {
    let ctx = ctx::Ctx {
        auth: auth.clone(),
        channel: channel::Channel::new(api.clone(), sealed),
        opener: app.ports().opener.clone(),
        clock: clock.clone(),
        runtime: app.runtime().clone(),
    };
    let inbox = inbox::Inbox::default();
    let mobile = Mobile::new(
        api.clone(),
        clock.clone(),
        app.runtime().clone(),
        app.slice(MOBILE_KEY, MobileView::default()),
    );
    let phone = Phone::new(
        ctx.clone(),
        api.clone(),
        inbox.clone(),
        mobile.clone(),
        app.slice(PHONE_KEY, PhoneView::default()),
        app.event(PHONE_DONE_EVENT),
        phone::open_stored(store, &app.config().data_dir)?,
    );
    let provider = ProviderAuth::new(
        ctx.clone(),
        api.clone(),
        app.slice(PROVIDER_KEY, ProviderAuthView::default()),
        app.slice(ENABLED_PROVIDERS_KEY, EnabledProvidersView::default()),
    );
    let link = Link::new(
        Login::new(ctx.clone(), app.slice(LOGIN_KEY, LoginView::default())),
        provider,
        Qr::new(ctx.clone(), app.slice(QR_KEY, QrView::default())),
        Approve::new(ctx, app.slice(APPROVE_KEY, ApproveView::default())),
        phone.clone(),
        mobile.clone(),
        inbox,
        clock,
        app.event(OPEN_EVENT),
    );
    app.provide(link.clone());
    rpc::register(app);
    watch_account(app, auth, &mobile);
    let weak_phone = Arc::downgrade(&phone.0);
    app.runtime().spawn(async move {
        if let Some(phone) = weak_phone.upgrade().map(Phone) {
            phone.resume().await;
        }
    });
    Ok(link)
}

fn watch_account(app: &Builder, auth: &Auth, mobile: &Mobile) {
    let mut changes = auth.subscribe();
    let weak = mobile.downgrade();
    app.runtime().spawn(async move {
        loop {
            match changes.recv().await {
                Ok(AuthChange::SignedIn | AuthChange::SignedOut) => {
                    let Some(mobile) = weak.upgrade() else {
                        return;
                    };
                    mobile.reset();
                }
                Ok(_) | Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => return,
            }
        }
    });
}

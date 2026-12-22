use sc_api::Api;
use sc_app::{App, Builder};
use sc_rpc::RpcError;
use sc_store::Store;
use serde::Deserialize;
use ts_rs::TS;

use crate::auth::Auth;
use crate::recovery::RecoveryReason;
use crate::stored;
use crate::view::AuthSession;

pub const SLICE_KEY: &str = "auth.session";

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct SetSession {
    pub token: String,
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct AskRelogin {
    pub reason: RecoveryReason,
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct SetOauthActive {
    pub active: bool,
}

pub fn register(app: &mut Builder, store: &Store, api: &Api) -> Result<Auth, sc_store::Error> {
    let doc = stored::open(store, &app.config().data_dir)?;
    let slice = app.slice(SLICE_KEY, AuthSession::default());
    let auth = Auth::new(api.clone(), doc, slice, app.runtime().clone());
    auth.start();
    app.provide(auth.clone());
    app.method("auth.status", status)
        .method("auth.set_session", set_session)
        .method("auth.logout", logout)
        .method("auth.refresh_premium", refresh_premium)
        .method("auth.renew", renew)
        .method("auth.dismiss", dismiss)
        .method("auth.ask_relogin", ask_relogin)
        .method("auth.set_oauth_active", set_oauth_active);
    Ok(auth)
}

async fn status(app: App, _: ()) -> Result<AuthSession, RpcError> {
    let auth = app.state::<Auth>();
    auth.ensure_user();
    Ok(auth.session())
}

async fn set_session(app: App, args: SetSession) -> Result<(), RpcError> {
    app.state::<Auth>().set_session(&args.token).await
}

async fn logout(app: App, _: ()) -> Result<(), RpcError> {
    app.state::<Auth>().logout().await;
    Ok(())
}

async fn refresh_premium(app: App, _: ()) -> Result<bool, RpcError> {
    Ok(app.state::<Auth>().refresh_premium().await)
}

async fn renew(app: App, _: ()) -> Result<(), RpcError> {
    app.state::<Auth>().renew().await;
    Ok(())
}

async fn dismiss(app: App, _: ()) -> Result<(), RpcError> {
    app.state::<Auth>().dismiss();
    Ok(())
}

async fn ask_relogin(app: App, args: AskRelogin) -> Result<(), RpcError> {
    app.state::<Auth>().ask_relogin(args.reason);
    Ok(())
}

async fn set_oauth_active(app: App, args: SetOauthActive) -> Result<(), RpcError> {
    app.state::<Auth>().set_oauth_active(args.active);
    Ok(())
}

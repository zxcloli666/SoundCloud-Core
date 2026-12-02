use sc_app::{App, Builder};
use sc_rpc::RpcError;
use sc_store::{Error as StoreError, Store};
use serde::Deserialize;
use tokio::sync::broadcast::error::RecvError;
use ts_rs::TS;

use crate::api::Api;
use crate::event::{ApiEvent, Refusal};
use crate::hosts::HostVerdict;
use crate::status;

pub const HOSTS_KEY: &str = "api.hosts";
pub const REFUSED_EVENT: &str = "api.refused";

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct ProbeArgs {
    pub force: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct ApiOfflineBypass {
    pub enabled: bool,
}

pub fn register(app: &mut Builder, store: &Store, api: &Api) -> Result<(), StoreError> {
    let status_doc = status::open(store, &app.config().data_dir)?;
    api.attach_status(status_doc);
    let mut hosts = api.hosts();
    let slice = app.slice(HOSTS_KEY, hosts.borrow_and_update().clone());
    let refused = app.event::<Refusal>(REFUSED_EVENT);
    let mut events = api.subscribe();
    app.runtime().spawn(async move {
        while hosts.changed().await.is_ok() {
            let value = hosts.borrow_and_update().clone();
            slice.set(value);
        }
    });
    app.runtime().spawn(async move {
        loop {
            match events.recv().await {
                Ok(ApiEvent::Refused(refusal)) => refused.emit(&refusal),
                Ok(_) | Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => return,
            }
        }
    });
    app.provide(api.clone());
    app.method("api.probe", probe)
        .method("api.dismiss_modal", dismiss_modal)
        .method("api.dismiss_banner", dismiss_banner)
        .method("api.reopen_modal", reopen_modal)
        .method("api.set_offline_bypass", set_offline_bypass);
    api.request_probe(false);
    Ok(())
}

async fn probe(app: App, args: ProbeArgs) -> Result<(), RpcError> {
    let api = app.state::<Api>();
    let main = api.hosts().borrow().main;
    if args.force || main != HostVerdict::Up {
        api.request_probe(args.force);
    }
    Ok(())
}

async fn dismiss_modal(app: App, _: ()) -> Result<(), RpcError> {
    app.state::<Api>().dismiss_modal();
    Ok(())
}

async fn dismiss_banner(app: App, _: ()) -> Result<(), RpcError> {
    app.state::<Api>().dismiss_banner();
    Ok(())
}

async fn reopen_modal(app: App, _: ()) -> Result<(), RpcError> {
    app.state::<Api>().reopen_modal();
    Ok(())
}

async fn set_offline_bypass(app: App, args: ApiOfflineBypass) -> Result<(), RpcError> {
    app.state::<Api>().set_offline_bypass(args.enabled);
    Ok(())
}

use sc_app::{App, Builder};
use sc_rpc::RpcError;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::scrobbler::Scrobbler;
use crate::status::{ScrobbleStatus, Service};
use crate::stored::Scrobble;

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct ScrobbleServiceArgs {
    pub service: Service,
}

#[derive(Debug, Clone, Deserialize, TS)]
pub struct ScrobbleTrackArgs {
    pub track: Scrobble,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct ListenbrainzTokenArgs {
    pub token: String,
}

pub(crate) fn register_methods(app: &mut Builder) {
    app.method("scrobble.status", status)
        .method("scrobble.refresh", refresh)
        .method("scrobble.disconnect", disconnect)
        .method("scrobble.now_playing", now_playing)
        .method("scrobble.submit", submit)
        .method("scrobble.lastfm_auth_start", lastfm_auth_start)
        .method("scrobble.lastfm_auth_finish", lastfm_auth_finish)
        .method("scrobble.lastfm_auth_cancel", lastfm_auth_cancel)
        .method("scrobble.listenbrainz_connect", listenbrainz_connect);
}

async fn status(app: App, _args: ()) -> Result<ScrobbleStatus, RpcError> {
    Ok(app.state::<Scrobbler>().status())
}

async fn refresh(app: App, _args: ()) -> Result<ScrobbleStatus, RpcError> {
    Ok(app.state::<Scrobbler>().refresh_profiles().await)
}

async fn disconnect(app: App, args: ScrobbleServiceArgs) -> Result<ScrobbleStatus, RpcError> {
    Ok(app.state::<Scrobbler>().disconnect(args.service).await)
}

async fn now_playing(app: App, args: ScrobbleTrackArgs) -> Result<(), RpcError> {
    app.state::<Scrobbler>().now_playing(args.track).await;
    Ok(())
}

async fn submit(app: App, args: ScrobbleTrackArgs) -> Result<(), RpcError> {
    app.state::<Scrobbler>().enqueue(args.track).await;
    Ok(())
}

async fn lastfm_auth_start(app: App, _args: ()) -> Result<(), RpcError> {
    app.state::<Scrobbler>().lastfm_auth_start().await
}

async fn lastfm_auth_finish(app: App, _args: ()) -> Result<Option<ScrobbleStatus>, RpcError> {
    let scrobbler = app.state::<Scrobbler>();
    let connected = scrobbler.lastfm_auth_check().await?;
    Ok(connected.then(|| scrobbler.status()))
}

async fn lastfm_auth_cancel(app: App, _args: ()) -> Result<(), RpcError> {
    app.state::<Scrobbler>().lastfm_auth_cancel();
    Ok(())
}

async fn listenbrainz_connect(
    app: App,
    args: ListenbrainzTokenArgs,
) -> Result<ScrobbleStatus, RpcError> {
    app.state::<Scrobbler>()
        .connect_listenbrainz_token(&args.token)
        .await
        .map_err(|message| RpcError::new("listenbrainz", message))
}

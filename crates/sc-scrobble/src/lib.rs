mod auth;
mod config;
mod error;
mod http;
mod lastfm;
mod legacy;
mod listenbrainz;
mod play;
mod played;
mod queue;
mod rpc;
mod rules;
mod scrobbler;
mod settings;
mod status;
mod stored;
mod tracker;
#[cfg(test)]
mod tracker_tests;

use sc_app::Builder;
use sc_net::Net;
use sc_store::{Doc, Error as StoreError, Store};

pub use config::{Endpoints, LastfmKeys, ScrobbleConfig, Timing};
pub use played::{Playback, PlayedTrack};
pub use rpc::{ListenbrainzTokenArgs, ScrobbleServiceArgs, ScrobbleTrackArgs};
pub use rules::{MIN_TRACK_SEC, is_long_enough, threshold};
pub use scrobbler::Scrobbler;
pub use status::{
    LIVE_KEY, LastError as ScrobbleError, Live, LivePhase, STATE_KEY, ScrobbleStatus, Service,
    ServiceStatus,
};
pub use stored::{Profile, Scrobble};
pub use tracker::{Action, Tracker};

const DOC_NAME: &str = "scrobble";

fn open(store: &Store, data_dir: &std::path::Path) -> Result<Doc<stored::Stored>, StoreError> {
    let existed = store.root().join(format!("{DOC_NAME}.json")).exists();
    let doc = store.doc::<stored::Stored>(DOC_NAME)?;
    if !existed && let Some(imported) = legacy::import(data_dir) {
        doc.set(imported);
    }
    Ok(doc)
}

pub fn register(
    app: &mut Builder,
    net: Net,
    store: &Store,
    config: ScrobbleConfig,
) -> Result<Scrobbler, StoreError> {
    let doc = open(store, &app.config().data_dir)?;
    let state = app.slice(STATE_KEY, ScrobbleStatus::default());
    let live = app.slice(LIVE_KEY, Live::default());
    let endpoints = config.endpoints;
    let lastfm = config.lastfm.and_then(|keys| {
        lastfm::Lastfm::new(
            net.clone(),
            &keys.key,
            &keys.secret,
            &endpoints.lastfm_api,
            &endpoints.lastfm_auth_page,
        )
    });
    let listenbrainz = listenbrainz::Listenbrainz::new(
        net,
        &endpoints.listenbrainz_api,
        &endpoints.listenbrainz_site,
        &app.config().version,
    );
    let drawing = app.watch_drawing();
    let scrobbler = Scrobbler::new(scrobbler::Parts {
        lastfm,
        listenbrainz,
        runtime: app.runtime().clone(),
        opener: app.ports().opener.clone(),
        timing: config.timing,
        doc,
        app_store: app.store().clone(),
        state,
        live,
        drawing,
    });
    app.provide(scrobbler.clone());
    rpc::register_methods(app);
    settings::follow(app, &scrobbler);
    scrobbler.start_flush_loop();
    scrobbler.start_drawing_loop();
    Ok(scrobbler)
}

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::time::{Duration, Instant as StdInstant};

use sc_api::Api;
use sc_api::testing::{app_builder, endpoints, net};
use sc_app::App;
use sc_audio::{Engine, EngineConfig, Event, Input, LoadOptions, StepConfig};
use sc_cache::{Bases, Deps, Prefs};
use sc_model::Track;
use sc_settings::Settings;
use sc_store::Store;
use serde_json::json;
use tempfile::TempDir;
use tokio::sync::{mpsc, watch};
use tokio::time::Instant;

use super::copy::Copies;
use super::job::Kit;
use super::listened::Meter;
use super::load::Current;
use super::notice::{DECK_KEY, NOTICE_EVENT, PlayerDeck};
use super::watchdog::Watchdog;
use super::{Deck, Pace};
use crate::clock::now_ms;
use crate::event::PlayerEvent;
use crate::player::{Player, Timing};

struct Harness {
    _app: App,
    player: Player,
    engine: Engine,
    deck: Deck,
    _dir: TempDir,
}

fn wav_bytes(secs: f64) -> Vec<u8> {
    let sr: u32 = 44_100;
    let frames = (secs * f64::from(sr)).round() as usize;
    let data = (frames * 4) as u32;
    let mut out = Vec::with_capacity(44 + data as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&sr.to_le_bytes());
    out.extend_from_slice(&(sr * 4).to_le_bytes());
    out.extend_from_slice(&4u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data.to_le_bytes());
    for i in 0..frames {
        let t = i as f64 / f64::from(sr);
        let v = ((t * std::f64::consts::TAU * 220.0).sin() * 0.25 * 32767.0) as i16;
        out.extend_from_slice(&v.to_le_bytes());
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

fn make_track(id: i64, secs: f64) -> Track {
    serde_json::from_value(json!({
        "id": id,
        "urn": format!("soundcloud:tracks:{id}"),
        "title": format!("track {id}"),
        "duration": (secs * 1000.0) as u64,
        "user": { "id": 1, "urn": "soundcloud:users:1", "username": "artist" },
    }))
    .unwrap()
}

async fn playing_harness(secs: f64, latency_frames: u32) -> Harness {
    let dir = tempfile::tempdir().unwrap();
    let net = net(dir.path());
    let base = "http://127.0.0.1:9".to_string();
    let api = Api::new(net.clone(), endpoints(&base, &base, &base));
    let store = Store::new(dir.path().join("state"), tokio::runtime::Handle::current());
    let mut builder = app_builder(dir.path());
    sc_settings::register(&mut builder, &store, None).unwrap();
    sc_api::register(&mut builder, &store, &api).unwrap();
    let auth = sc_auth::register(&mut builder, &store, &api).unwrap();
    let player = crate::register(&mut builder, &store, &api, Timing::default()).unwrap();
    let (_prefs, prefs_rx) = watch::channel(Prefs::default());
    let bases = Bases {
        api: base.clone(),
        api_star: base.clone(),
        stream: base.clone(),
        stream_star: base.clone(),
        storage: base.clone(),
        storage_star: base,
    };
    let deps = Deps {
        net,
        api,
        auth: auth.clone(),
        store,
        bases,
        roots: None,
        transcoder: None,
        decryptor: None,
        prefs: prefs_rx,
        playing: player.playing(),
    };
    let cache = sc_cache::register(&mut builder, deps).unwrap();
    let step = StepConfig {
        channels: 2,
        sample_rate: 48_000,
        buffer_frames: 2048,
        latency_frames,
        jitter_ms: 0,
    };
    let engine = Engine::start_stepping(EngineConfig::default(), step, None);
    engine.set_volume(0.0);
    let view = builder.slice(DECK_KEY, PlayerDeck::default());
    let notices = builder.event(NOTICE_EVENT);
    let app = builder.build();

    let track = make_track(1, secs);
    player.play(track.clone(), None, None);
    let seq = player.now().play_seq;
    engine
        .load(Input::Bytes(wav_bytes(secs).into()), LoadOptions::default())
        .await
        .unwrap();

    let deadline = StdInstant::now() + Duration::from_secs(5);
    while engine.position() < 0.2 {
        assert!(StdInstant::now() < deadline, "engine did not advance");
        tokio::task::yield_now().await;
    }
    let sample = engine.clock_sample();
    player.set_clock_at(sample.pos, sample.playing, sample.at_ms);

    let (tx, _jobs) = mpsc::unbounded_channel();
    let track = Arc::new(track);
    let deck = Deck {
        kit: Kit {
            player: player.clone(),
            engine: engine.clone(),
            cache,
            copies: Copies::default(),
            local: None,
            epoch: Arc::new(AtomicU64::new(1)),
            tx,
        },
        auth,
        scrobbler: None,
        pace: Pace::default(),
        view,
        notices,
        settings: Settings::default(),
        loading: None,
        current: Some(Current {
            epoch: 1,
            seq,
            track: track.clone(),
            file: track,
            duration: secs,
            accepted_short: false,
            ended: false,
            received: 0,
            pending_seek: None,
        }),
        awaiting_engine: false,
        pos: sample.pos,
        ended: None,
        crossfade: None,
        crossfade_checked: 0,
        forward_seek: None,
        watchdog: Watchdog::default(),
        healed: HashSet::new(),
        meter: Meter::default(),
        history_token: 0,
        seek: None,
        seek_seq: 0,
        preload_at: None,
        born: Instant::now(),
    };

    Harness {
        _app: app,
        player,
        engine,
        deck,
        _dir: dir,
    }
}

mod seek;

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use sc_api::Api;
use sc_api::testing::{app_builder, endpoints, net};
use sc_app::{App, Change};
use sc_audio::{Engine, EngineConfig, OutputTick, StepConfig};
use sc_cache::{Bases, Cache, Deps, Prefs};
use sc_player::{CLOCK_KEY, DECK_KEY, Pace, Parts, Player, PlayerClock, Timing};
use sc_store::Store;
use tempfile::TempDir;
use tokio::sync::watch;
use tokio::task::AbortHandle;

use crate::wav::{audible_at, extrapolate, parse_clock, start_wav_server};

#[derive(Clone, Copy)]
pub struct ClockPub {
    pub at: Instant,
    pub clock: PlayerClock,
}

pub struct SteppingRig {
    pub app: App,
    pub player: Player,
    pub engine: Engine,
    pub cache: Cache,
    ticks: Arc<Mutex<Vec<OutputTick>>>,
    pubs: Arc<Mutex<Vec<ClockPub>>>,
    _server: AbortHandle,
    _bus_task: AbortHandle,
    _dir: TempDir,
}

impl SteppingRig {
    pub async fn start(step: StepConfig, wavs: Vec<(i64, Vec<u8>)>) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let (base, server) = start_wav_server(wavs).await;
        let net = net(dir.path());
        let api = Api::new(net.clone(), endpoints(&base, &base, &base));
        let store = Store::new(dir.path().join("state"), tokio::runtime::Handle::current())
            .with_throttle(Duration::from_millis(20));
        let mut builder = app_builder(dir.path());
        sc_settings::register(&mut builder, &store, None).unwrap();
        sc_api::register(&mut builder, &store, &api).unwrap();
        let auth = sc_auth::register(&mut builder, &store, &api).unwrap();
        let player = sc_player::register(&mut builder, &store, &api, Timing::default()).unwrap();
        let (_prefs, prefs_rx) = watch::channel(Prefs::default());
        let cache = sc_cache::register(
            &mut builder,
            Deps {
                net,
                api,
                auth: auth.clone(),
                store,
                bases: Bases {
                    api: base.clone(),
                    api_star: base.clone(),
                    stream: base.clone(),
                    stream_star: base.clone(),
                    storage: base.clone(),
                    storage_star: base,
                },
                roots: None,
                transcoder: None,
                decryptor: None,
                prefs: prefs_rx,
                playing: player.playing(),
            },
        )
        .unwrap();
        let ticks = Arc::new(Mutex::new(Vec::new()));
        let rec = ticks.clone();
        let engine = Engine::start_stepping(
            EngineConfig::default(),
            step,
            Some(Arc::new(move |tick| {
                if tick.source_after > tick.source_before {
                    rec.lock().unwrap().push(tick);
                }
            })),
        );
        engine.set_volume(0.0);
        sc_player::bind(
            &mut builder,
            &player,
            Parts {
                engine: engine.clone(),
                cache: cache.clone(),
                auth: auth.clone(),
                scrobbler: None,
                local: None,
                pace: Pace {
                    tick: Duration::from_millis(50),
                    preload_delay: Duration::from_millis(50),
                    ..Pace::default()
                },
            },
        );
        let app = builder.build();
        auth.set_session("token").await.unwrap();
        for _ in 0..100 {
            if auth.session().user.is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let pubs = Arc::new(Mutex::new(Vec::new()));
        let pubs_ref = pubs.clone();
        let mut bus = app.store().bus().subscribe();
        let bus_task = tokio::spawn(async move {
            while let Ok(change) = bus.recv().await {
                if let Change::Slice(slice) = change
                    && slice.key.as_ref() == CLOCK_KEY
                    && let Some(clock) = parse_clock(&slice.value)
                {
                    pubs_ref.lock().unwrap().push(ClockPub {
                        at: Instant::now(),
                        clock,
                    });
                }
            }
        });
        Self {
            app,
            player,
            engine,
            cache,
            ticks,
            pubs,
            _server: server,
            _bus_task: bus_task.abort_handle(),
            _dir: dir,
        }
    }

    pub fn current_clock(&self) -> PlayerClock {
        let v = self.app.store().get(CLOCK_KEY).unwrap().value;
        parse_clock(&v).unwrap()
    }

    pub async fn wait_playing(&self, id: i64) {
        let want = format!("soundcloud:tracks:{id}");
        for _ in 0..250 {
            let loaded = self
                .app
                .store()
                .get(DECK_KEY)
                .is_some_and(|s| s.value["file"] == want && s.value["loading"] == false);
            if loaded && self.engine.is_playing() && self.player.clock().playing {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("track {id} did not start playing");
    }

    pub async fn wait_ticks_past(&self, target: Instant) {
        for _ in 0..100 {
            let covered = self.ticks.lock().unwrap().last().is_some_and(|tk| {
                let end = tk.at
                    + Duration::from_secs_f64(
                        tk.latency_secs + tk.frames as f64 / f64::from(tk.sample_rate),
                    );
                end >= target
            });
            if covered {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    pub fn check_window(
        &self,
        win_start: Instant,
        win_end: Instant,
        win_start_unix: f64,
        duration: f64,
        max_allowed_err: f64,
        label: &str,
    ) -> usize {
        let pubs = self.pubs.lock().unwrap().clone();
        let ticks = self.ticks.lock().unwrap().clone();
        let win_end_unix =
            win_start_unix + win_end.duration_since(win_start).as_secs_f64() * 1000.0;
        let recv_unix = |at: Instant| {
            if at >= win_start {
                win_start_unix + at.duration_since(win_start).as_secs_f64() * 1000.0
            } else {
                win_start_unix - win_start.duration_since(at).as_secs_f64() * 1000.0
            }
        };
        let mut eff_unix = Vec::with_capacity(pubs.len());
        let mut last = f64::NEG_INFINITY;
        for p in &pubs {
            let at = recv_unix(p.at).min(p.clock.at as f64).max(last);
            eff_unix.push(at);
            last = at;
        }
        let mut cur = pubs
            .iter()
            .zip(eff_unix.iter())
            .rev()
            .find(|(_, at)| **at <= win_start_unix)
            .map(|(p, _)| p.clock)
            .unwrap_or_else(|| self.current_clock());
        let mut pub_idx = eff_unix.partition_point(|at| *at <= win_start_unix);
        let pub_count = eff_unix
            .iter()
            .filter(|at| **at > win_start_unix && **at <= win_end_unix)
            .count();

        let step = Duration::from_secs_f64(1.0 / 60.0);
        let mut t = win_start;
        let mut prev: Option<f64> = None;
        let mut prev_cur = cur;
        let mut backward = 0usize;
        let mut back_info = String::new();
        let mut max_err = 0.0f64;
        let mut worst = String::new();
        while t <= win_end {
            let now_ms = win_start_unix + t.duration_since(win_start).as_secs_f64() * 1000.0;
            while pub_idx < pubs.len() && eff_unix[pub_idx] <= now_ms {
                prev_cur = cur;
                cur = pubs[pub_idx].clock;
                pub_idx += 1;
            }
            let drawn = extrapolate(&cur, duration, now_ms);
            if let Some(p) = prev
                && drawn + 1e-6 < p
            {
                backward += 1;
                if back_info.is_empty() {
                    back_info = format!(
                        "t=+{:.0}ms now_ms={now_ms:.1} prev={p:.6} drawn={drawn:.6} prev_cur={prev_cur:?} cur={cur:?} pubs={pub_count}",
                        t.duration_since(win_start).as_secs_f64() * 1000.0
                    );
                }
            }
            if let Some(aud) = audible_at(&ticks, t) {
                let err = (drawn - aud).abs();
                if err > max_err {
                    max_err = err;
                    worst = format!(
                        "t=+{:.0}ms drawn={drawn:.4} aud={aud:.4} cur={cur:?}",
                        t.duration_since(win_start).as_secs_f64() * 1000.0
                    );
                }
            }
            prev = Some(drawn);
            t += step;
        }
        assert_eq!(
            backward,
            0,
            "{label}: moved backward {backward} times ({back_info}) ticks={} first_src={:?} last_src={:?} tail_ms={:.1} max_dt_ms={:.1} eng_pos={:.4} eng_playing={}",
            ticks.len(),
            ticks.first().map(|tk| tk.source_before),
            ticks.last().map(|tk| tk.source_after),
            ticks.last().map_or(f64::NAN, |tk| {
                let end = tk.at
                    + Duration::from_secs_f64(
                        tk.latency_secs + tk.frames as f64 / f64::from(tk.sample_rate),
                    );
                if end >= win_end {
                    end.duration_since(win_end).as_secs_f64() * 1000.0
                } else {
                    -(win_end.duration_since(end).as_secs_f64() * 1000.0)
                }
            }),
            ticks
                .windows(2)
                .map(|w| w[1].at.saturating_duration_since(w[0].at).as_secs_f64() * 1000.0)
                .fold(0.0f64, f64::max),
            self.engine.position(),
            self.engine.is_playing(),
        );
        assert!(
            max_err < max_allowed_err,
            "{label}: max_err={max_err:.4}s >= {max_allowed_err:.4}s pubs={pub_count} {worst} win_pubs={:?}",
            pubs.iter()
                .filter(|p| p.at > win_start && p.at <= win_end)
                .map(|p| (
                    p.at.duration_since(win_start).as_millis(),
                    p.clock.pos,
                    p.clock.at,
                    p.clock.rate,
                ))
                .collect::<Vec<_>>(),
        );
        pub_count
    }
}

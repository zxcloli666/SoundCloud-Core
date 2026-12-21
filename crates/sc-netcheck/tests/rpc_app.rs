use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sc_app::{App, Config, NoPicker, Opener, PortError, Ports, Window};
use sc_net::{Net, NetConfig, Tier};
use sc_netcheck::model::{
    EdgeSnapshot, Hint, Internet, NetReport, REPORT_VERSION, Remote, ReportAppInfo, Trigger,
    Verdict,
};
use sc_netcheck::{NetCheckConfig, SLICE_KEY, store};
use serde_json::{Value, json};
use tokio::runtime::Handle;

struct StubWindow;

impl Window for StubWindow {
    fn minimize(&self) -> Result<(), PortError> {
        Ok(())
    }

    fn toggle_maximize(&self) -> Result<(), PortError> {
        Ok(())
    }

    fn close(&self) -> Result<(), PortError> {
        Ok(())
    }

    fn start_drag(&self) -> Result<(), PortError> {
        Ok(())
    }

    fn set_fullscreen(&self, _fullscreen: bool) -> Result<(), PortError> {
        Ok(())
    }

    fn is_fullscreen(&self) -> Result<bool, PortError> {
        Ok(false)
    }
}

struct StubOpener;

impl Opener for StubOpener {
    fn open_url(&self, _url: &str) -> Result<(), PortError> {
        Ok(())
    }

    fn reveal_path(&self, _path: &Path) -> Result<(), PortError> {
        Ok(())
    }
}

fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sc-netcheck-{label}-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn build_app(data_dir: &Path, config: NetCheckConfig) -> (App, Net) {
    let net_config = NetConfig::new(data_dir, data_dir.join("cache"));
    let net = Net::new(net_config).unwrap();
    let app_config = Config {
        version: "9.2.0".to_string(),
        data_dir: data_dir.to_path_buf(),
        cache_dir: data_dir.join("cache"),
    };
    let ports = Ports {
        window: Arc::new(StubWindow),
        opener: Arc::new(StubOpener),
        picker: Arc::new(NoPicker),
    };
    let app = App::builder(app_config, Handle::current(), ports)
        .module(|builder| {
            sc_netcheck::register(builder, net.clone(), config);
        })
        .build();
    (app, net)
}

fn saved_report(probe_missing: bool) -> NetReport {
    NetReport {
        version: REPORT_VERSION,
        at_ms: 1_790_000_000_000,
        trigger: Trigger::Manual,
        reason: None,
        duration_ms: 900,
        app: ReportAppInfo {
            version: "9.2.0".to_string(),
            os: "linux".to_string(),
            arch: "x86_64".to_string(),
            install: "deb".to_string(),
        },
        verdict: Verdict::Ok,
        hint: Hint::None,
        remote: Remote::Unknown,
        internet: Internet::Online,
        targets: Vec::new(),
        doh: Vec::new(),
        env: None,
        probe_missing,
        edge: EdgeSnapshot::default(),
        recent: Vec::new(),
        addrs: Vec::new(),
        volume: None,
        relay_volume: Vec::new(),
        pro_volume: Vec::new(),
        call: None,
    }
}

#[tokio::test]
async fn registers_slice_methods_and_exports_typescript() {
    let dir = temp_dir("ts");
    let (app, _net) = build_app(&dir, NetCheckConfig::default());

    for method in [
        "netcheck.run",
        "netcheck.last",
        "netcheck.report_text",
        "netcheck.auto",
        "netcheck.verdict",
    ] {
        assert!(app.has_method(method), "missing {method}");
    }

    let ts = app.typescript();
    assert!(ts.contains("\"netcheck.state\": NetCheckState;"), "{ts}");
    assert!(ts.contains("\"netcheck.run\":"), "{ts}");
    assert!(ts.contains("\"netcheck.last\":"), "{ts}");
    assert!(ts.contains("\"netcheck.report_text\":"), "{ts}");
    assert!(ts.contains("\"netcheck.auto\":"), "{ts}");
    assert!(ts.contains("\"netcheck.verdict\":"), "{ts}");

    let last = app.dispatch("netcheck.last", Value::Null).await.unwrap();
    assert_eq!(last, Value::Null);

    let err = app
        .dispatch("netcheck.report_text", Value::Null)
        .await
        .unwrap_err();
    assert_eq!(err.code, "no_report");

    std::fs::remove_dir_all(&dir).unwrap();
}

#[tokio::test]
async fn hydrates_persisted_report_into_slice_and_localized_report_text() {
    let dir = temp_dir("hydrate");
    let path = store::path(&dir);
    let (_, bytes) = store::bounded(vec![saved_report(true)]);
    store::save(&path, bytes).await;

    let (app, _net) = build_app(&dir, NetCheckConfig::default());

    let mut hydrated = false;
    for _ in 0..40 {
        let last = app.dispatch("netcheck.last", Value::Null).await.unwrap();
        if !last.is_null() {
            hydrated = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(hydrated);

    let snapshot = app.snapshot(&[SLICE_KEY.to_string()]);
    assert_eq!(snapshot.slices.len(), 1);
    assert_eq!(snapshot.slices[0].value["running"], json!(false));
    assert_eq!(
        snapshot.slices[0].value["report"]["probe_missing"],
        json!(true)
    );

    let en = app
        .dispatch("netcheck.report_text", Value::Null)
        .await
        .unwrap();
    let en = en.as_str().unwrap();
    assert!(en.contains("env: os probe missing"), "{en}");

    let ru = app
        .dispatch("netcheck.report_text", json!({ "lang": "ru" }))
        .await
        .unwrap();
    let ru = ru.as_str().unwrap();
    assert!(ru.contains("Проверка сети SoundCloud Desktop"), "{ru}");
    assert!(ru.contains("проверка ОС недоступна"), "{ru}");

    std::fs::remove_dir_all(&dir).unwrap();
}

#[tokio::test]
async fn auto_check_requested_event_starts_a_check_without_os_probe() {
    let dir = temp_dir("auto");
    let (app, net) = build_app(&dir, NetCheckConfig::default());

    tokio::task::yield_now().await;
    for _ in 0..5 {
        net.edge().note("images", Tier::Direct, false);
    }

    let mut started = None;
    for _ in 0..50 {
        let snap = app.snapshot(&[SLICE_KEY.to_string()]);
        let value = &snap.slices[0].value;
        if value["report"].is_object() {
            started = Some(value.clone());
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let state = started.expect("AutoCheckRequested should trigger a check");
    assert_eq!(state["report"]["trigger"], json!("auto"));
    assert_eq!(state["report"]["reason"], json!("edge-pin"));
    assert_eq!(state["report"]["probe_missing"], json!(true));

    std::fs::remove_dir_all(&dir).unwrap();
}

use std::fs;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sc_app::testing::ScriptedPicker;
use sc_app::{App, Change, Config, Opener, PortError, Ports, Window};
use sc_news::{Catalog, DISCORD_NEWS_ID, NewsAccent, NewsDef, NewsHandle, STATE_KEY};
use sc_settings::SettingsHandle;
use sc_store::Store;
use serde_json::{Value, json};
use tempfile::TempDir;

const DEADLINE: Duration = Duration::from_secs(30);

fn run_in_temp<F, Fut>(f: F)
where
    F: FnOnce(PathBuf) -> Fut,
    Fut: Future<Output = ()>,
{
    let dir = TempDir::new().unwrap();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(f(dir.path().to_path_buf()));
    drop(rt);
}

struct NoWindow;

impl Window for NoWindow {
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

struct NoOpener;

impl Opener for NoOpener {
    fn open_url(&self, _url: &str) -> Result<(), PortError> {
        Ok(())
    }

    fn reveal_path(&self, _path: &Path) -> Result<(), PortError> {
        Ok(())
    }
}

struct Rig {
    app: App,
    news: NewsHandle,
    settings: SettingsHandle,
}

impl Rig {
    fn open(root: &Path) -> Self {
        Self::open_with(root, None)
    }

    fn open_with(root: &Path, catalog: Option<Catalog>) -> Self {
        let config = Config {
            version: "0.1.0".into(),
            data_dir: root.to_path_buf(),
            cache_dir: root.join("cache"),
        };
        let ports = Ports {
            window: Arc::new(NoWindow),
            opener: Arc::new(NoOpener),
            picker: Arc::new(ScriptedPicker::default()),
        };
        let runtime = tokio::runtime::Handle::current();
        let store = Store::new(root.join("state"), runtime.clone())
            .with_throttle(Duration::from_millis(20));
        let mut builder = App::builder(config, runtime, ports);
        let settings = sc_settings::register(&mut builder, &store, None).unwrap();
        let news = match catalog {
            Some(catalog) => {
                sc_news::register_with(&mut builder, &store, settings.clone(), catalog).unwrap()
            }
            None => sc_news::register(&mut builder, &store, settings.clone()).unwrap(),
        };
        Self {
            app: builder.build(),
            news,
            settings,
        }
    }

    fn slice(&self) -> Value {
        Value::clone(&self.app.store().get(STATE_KEY).unwrap().value)
    }

    async fn flush(self) {
        self.news.flush().await.unwrap();
        self.settings.flush().await.unwrap();
    }
}

async fn wait_slice(
    rx: &mut tokio::sync::broadcast::Receiver<Change>,
    key: &str,
    check: impl Fn(&Value) -> bool,
) -> Value {
    tokio::time::timeout(DEADLINE, async {
        loop {
            if let Ok(Change::Slice(slice)) = rx.recv().await
                && &*slice.key == key
                && check(&slice.value)
            {
                return Value::clone(&slice.value);
            }
        }
    })
    .await
    .expect("slice did not update within deadline")
}

#[test]
fn legacy_v0_migration_filters_dirty_entries_and_runs_once() {
    run_in_temp(|root| async move {
        let legacy = json!({
            "state": {
                "permanentlyDismissed": [DISCORD_NEWS_ID, 42, "", null, DISCORD_NEWS_ID, "old-banner"]
            },
            "version": 0
        });
        fs::write(root.join("news.json"), legacy.to_string()).unwrap();

        let rig = Rig::open(&root);
        assert!(rig.news.state().items.is_empty());
        assert_eq!(rig.slice()["items"], json!([]));
        rig.flush().await;

        let saved: Value =
            serde_json::from_str(&fs::read_to_string(root.join("state/news.json")).unwrap())
                .unwrap();
        assert_eq!(saved["version"], 1);
        assert_eq!(
            saved["value"]["dismissed"],
            json!([DISCORD_NEWS_ID, "old-banner"])
        );

        fs::write(
            root.join("news.json"),
            json!({ "state": { "dismissed": [] }, "version": 1 }).to_string(),
        )
        .unwrap();
        let reopened = Rig::open(&root);
        assert!(reopened.news.state().items.is_empty());
        reopened.flush().await;
    });
}

#[test]
fn legacy_v1_migration_imports_dismissed_ids() {
    run_in_temp(|root| async move {
        let legacy = json!({
            "state": { "dismissed": [DISCORD_NEWS_ID, DISCORD_NEWS_ID, 7] },
            "version": 1
        });
        fs::write(root.join("news.json"), legacy.to_string()).unwrap();

        let rig = Rig::open(&root);
        assert!(rig.news.state().items.is_empty());
        rig.flush().await;

        let saved: Value =
            serde_json::from_str(&fs::read_to_string(root.join("state/news.json")).unwrap())
                .unwrap();
        assert_eq!(saved["value"]["dismissed"], json!([DISCORD_NEWS_ID]));
    });
}

#[test]
fn corrupt_legacy_file_falls_back_to_default_catalog() {
    run_in_temp(|root| async move {
        fs::write(root.join("news.json"), "{not valid json").unwrap();

        let rig = Rig::open(&root);
        let state = rig.news.state();
        assert_eq!(state.items.len(), 1);
        assert_eq!(state.items[0].id, DISCORD_NEWS_ID);
        assert_eq!(state.items[0].accent, NewsAccent::Sky);
        assert_eq!(state.items[0].image, None);
        assert_eq!(state.close_label, "Close");
        rig.flush().await;
    });
}

#[test]
fn dismiss_rpc_is_idempotent_and_persists_across_restart() {
    run_in_temp(|root| async move {
        let rig = Rig::open(&root);
        assert_eq!(rig.news.state().items.len(), 1);

        rig.app
            .dispatch("news.dismiss", json!({ "id": "" }))
            .await
            .unwrap();
        rig.app
            .dispatch("news.dismiss", json!({ "id": "unknown-id" }))
            .await
            .unwrap();
        assert_eq!(rig.news.state().items.len(), 1);

        rig.app
            .dispatch("news.dismiss", json!({ "id": DISCORD_NEWS_ID }))
            .await
            .unwrap();
        rig.app
            .dispatch("news.dismiss", json!({ "id": DISCORD_NEWS_ID }))
            .await
            .unwrap();
        assert!(rig.news.state().items.is_empty());
        assert_eq!(rig.slice()["items"], json!([]));
        rig.flush().await;

        let saved: Value =
            serde_json::from_str(&fs::read_to_string(root.join("state/news.json")).unwrap())
                .unwrap();
        assert_eq!(saved["value"]["dismissed"], json!([DISCORD_NEWS_ID]));

        let restarted = Rig::open(&root);
        assert!(restarted.news.state().items.is_empty());
        assert_eq!(restarted.slice()["items"], json!([]));
        restarted.flush().await;
    });
}

#[test]
fn language_change_rerenders_news_slice() {
    run_in_temp(|root| async move {
        let rig = Rig::open(&root);
        assert_eq!(rig.news.state().items[0].title, "We have a Discord server!");
        assert_eq!(rig.news.state().close_label, "Close");

        let mut rx = rig.app.store().bus().subscribe();
        rig.app
            .dispatch("settings.patch", json!({ "language": "ru" }))
            .await
            .unwrap();
        let ru = wait_slice(&mut rx, STATE_KEY, |value| value["closeLabel"] == "Закрыть").await;
        assert_eq!(ru["items"][0]["title"], "У нас появился Discord!");
        assert!(
            ru["items"][0]["body"]
                .as_str()
                .unwrap()
                .contains("https://discord.gg/xQcGBP8fGG")
        );

        rig.app
            .dispatch("settings.patch", json!({ "language": "tr" }))
            .await
            .unwrap();
        let tr = wait_slice(&mut rx, STATE_KEY, |value| value["closeLabel"] == "Kapat").await;
        assert_eq!(tr["items"][0]["title"], "Discord sunucumuz var!");
        rig.flush().await;
    });
}

#[test]
fn disabled_catalog_and_typescript_schema_export() {
    run_in_temp(|root| async move {
        let disabled = Catalog {
            enabled: false,
            entries: vec![NewsDef {
                id: DISCORD_NEWS_ID,
                title_key: "news.discord_title",
                description_key: "news.discord_description",
                body_key: "news.discord_body",
                accent: NewsAccent::Emerald,
                image: Some("https://cdn.example/banner.png"),
            }],
        };
        let rig = Rig::open_with(&root, Some(disabled));
        assert!(rig.news.state().items.is_empty());
        let ts = rig.app.typescript();
        assert!(ts.contains("\"news.state\": NewsState;"));
        assert!(ts.contains("\"news.dismiss\": { args: NewsDismiss, out: null };"));
        assert!(ts.contains("export type NewsAccent ="));
        assert!(ts.contains("export type NewsItem ="));
        assert!(ts.contains("export type NewsState ="));
        assert!(ts.contains("export type NewsDismiss ="));
        rig.flush().await;
    });
}

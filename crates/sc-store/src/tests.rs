use std::fs;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::runtime::Handle;

use crate::atomic;
use crate::legacy;
use crate::{Doc, DocOptions, Error, Kv, Migrations, Store};

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
struct Sample {
    count: u32,
    #[serde(default)]
    label: String,
    #[serde(default)]
    steps: Vec<u32>,
}

async fn wait_clean<T: Serialize + Send + Sync + 'static>(doc: &Doc<T>, timeout: Duration) {
    let deadline = Instant::now() + timeout;
    while doc.is_dirty() {
        assert!(Instant::now() < deadline, "doc did not flush in time");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[test]
fn only_a_bare_doc_name_is_taken() {
    assert_eq!(atomic::doc_file_name("sc-voice").unwrap(), "sc-voice.json");
    assert_eq!(
        atomic::doc_file_name("sc-settings.json").unwrap(),
        "sc-settings.json"
    );
    for bad in [
        "",
        ".",
        "..",
        ".json",
        ".hidden",
        "../sc-voice",
        "chat/x",
        "chat\\x",
        "C:x",
        "a..b",
        "bad\0name",
    ] {
        assert!(
            matches!(atomic::doc_file_name(bad), Err(Error::InvalidName(_))),
            "{bad}"
        );
    }
}

#[tokio::test]
async fn flush_on_clean_missing_doc_never_creates_a_file() {
    let dir = TempDir::new().unwrap();
    let store = Store::new(dir.path(), Handle::current());
    let doc: Doc<Sample> = store.doc("missing").unwrap();
    assert_eq!(doc.get(), Sample::default());
    assert!(!doc.path().exists());
    doc.flush().await.unwrap();
    assert!(!doc.path().exists());
}

#[tokio::test]
async fn save_and_reload_uses_plain_version_value_envelope() {
    let dir = TempDir::new().unwrap();
    let store = Store::new(dir.path(), Handle::current());
    let doc: Doc<Sample> = store.doc_with("state", Migrations::new(3)).unwrap();
    doc.set(Sample {
        count: 7,
        label: "hello".into(),
        steps: vec![1, 2],
    });
    doc.flush().await.unwrap();

    let raw: Value = serde_json::from_slice(&fs::read(doc.path()).unwrap()).unwrap();
    assert_eq!(
        raw,
        json!({
            "version": 3,
            "value": {
                "count": 7,
                "label": "hello",
                "steps": [1, 2]
            }
        })
    );

    drop(doc);
    let reopened: Doc<Sample> = store.doc_with("state", Migrations::new(3)).unwrap();
    assert_eq!(reopened.get().count, 7);
    assert_eq!(reopened.get().label, "hello");
    assert_eq!(reopened.get().steps, vec![1, 2]);
}

#[tokio::test]
async fn atomic_write_survives_crash_between_temp_write_and_rename() {
    let dir = TempDir::new().unwrap();
    let store = Store::new(dir.path(), Handle::current());
    let doc: Doc<Sample> = store.doc("player").unwrap();
    doc.set(Sample {
        count: 1,
        label: "committed".into(),
        steps: vec![],
    });
    doc.flush().await.unwrap();
    let target = doc.path().to_path_buf();
    let broken = doc.broken_path();
    drop(doc);

    let crashed_temp = atomic::write_temp(
        &target,
        br#"{"version":1,"value":{"count":2,"label":"uncommitted","steps":[]}}"#,
        99,
    )
    .unwrap();
    assert!(crashed_temp.exists());

    let partial_temp = atomic::temp_path(&target, 100);
    fs::write(&partial_temp, b"{\"version\":1,\"val").unwrap();

    let reopened: Doc<Sample> = store.doc("player").unwrap();
    assert_eq!(reopened.get().count, 1);
    assert_eq!(reopened.get().label, "committed");
    assert!(!broken.exists());

    reopened.set(Sample {
        count: 3,
        label: "recovered".into(),
        steps: vec![],
    });
    reopened.flush().await.unwrap();
    drop(reopened);

    let after: Doc<Sample> = store.doc("player").unwrap();
    assert_eq!(after.get().count, 3);
    assert_eq!(after.get().label, "recovered");
}

#[tokio::test]
async fn throttle_collapses_writes() {
    let dir = TempDir::new().unwrap();
    let store = Store::new(dir.path(), Handle::current()).with_throttle(Duration::from_millis(80));
    let doc: Doc<Sample> = store.doc("throttled").unwrap();

    for i in 1..=25 {
        doc.update(|s| {
            s.count = i;
        });
    }
    assert!(doc.is_dirty());
    wait_clean(&doc, Duration::from_secs(2)).await;
    assert_eq!(doc.write_count(), 1);

    let disk: Value = serde_json::from_slice(&fs::read(doc.path()).unwrap()).unwrap();
    assert_eq!(disk["value"]["count"], 25);

    for i in 26..=35 {
        doc.update(|s| {
            s.count = i;
        });
    }
    wait_clean(&doc, Duration::from_secs(2)).await;
    assert_eq!(doc.write_count(), 2);

    let disk: Value = serde_json::from_slice(&fs::read(doc.path()).unwrap()).unwrap();
    assert_eq!(disk["value"]["count"], 35);
}

#[tokio::test]
async fn flush_writes_now_and_skips_redundant_throttled_write() {
    let dir = TempDir::new().unwrap();
    let store = Store::new(dir.path(), Handle::current()).with_throttle(Duration::from_millis(60));
    let doc: Doc<Sample> = store.doc("flush-now").unwrap();

    doc.set(Sample {
        count: 42,
        label: "now".into(),
        steps: vec![],
    });
    doc.flush().await.unwrap();
    assert_eq!(doc.write_count(), 1);
    assert!(!doc.is_dirty());

    tokio::time::sleep(Duration::from_millis(140)).await;
    assert_eq!(doc.write_count(), 1);
}

#[tokio::test]
async fn drop_flushes_pending_writes() {
    let dir = TempDir::new().unwrap();
    let store = Store::new(dir.path(), Handle::current()).with_throttle(Duration::from_secs(60));
    let path;
    {
        let doc: Doc<Sample> = store.doc("drop-flush").unwrap();
        let clone = doc.clone();
        path = doc.path().to_path_buf();
        clone.set(Sample {
            count: 99,
            label: "flushed-on-drop".into(),
            steps: vec![],
        });
        drop(clone);
        assert!(doc.is_dirty());
    }

    assert!(path.exists());
    let reopened: Doc<Sample> = store.doc("drop-flush").unwrap();
    assert_eq!(reopened.get().count, 99);
    assert_eq!(reopened.get().label, "flushed-on-drop");
}

#[tokio::test]
async fn broken_file_kept_aside_once_and_not_deleted() {
    let dir = TempDir::new().unwrap();
    let target = dir.path().join("settings.json");
    let first_broken = b"{not valid json";
    fs::write(&target, first_broken).unwrap();

    let store = Store::new(dir.path(), Handle::current());
    let doc: Doc<Sample> = store.doc("settings").unwrap();
    assert_eq!(doc.get(), Sample::default());

    let broken = doc.broken_path();
    assert_eq!(broken, dir.path().join("settings.json.broken"));
    assert_eq!(fs::read(&broken).unwrap(), first_broken);
    assert!(!target.exists());
    drop(doc);

    let second_broken = b"{\"version\":1,\"value\":\"wrong-shape\"}";
    fs::write(&target, second_broken).unwrap();
    let doc2: Doc<Sample> = store.doc("settings").unwrap();
    assert_eq!(doc2.get(), Sample::default());
    assert_eq!(fs::read(&broken).unwrap(), first_broken);

    doc2.set(Sample {
        count: 5,
        label: "fresh".into(),
        steps: vec![],
    });
    doc2.flush().await.unwrap();
    assert_eq!(fs::read(&broken).unwrap(), first_broken);
    let raw: Value = serde_json::from_slice(&fs::read(&target).unwrap()).unwrap();
    assert_eq!(raw["value"]["count"], 5);
}

#[tokio::test]
async fn unsupported_version_and_failed_migration_keep_file_aside() {
    let dir = TempDir::new().unwrap();
    let store = Store::new(dir.path(), Handle::current());

    let future_path = dir.path().join("future.json");
    let future_raw = br#"{"version":99,"value":{"count":12,"label":"new","steps":[]}}"#;
    fs::write(&future_path, future_raw).unwrap();
    let doc: Doc<Sample> = store.doc_with("future", Migrations::new(2)).unwrap();
    assert_eq!(doc.get(), Sample::default());
    assert_eq!(fs::read(doc.broken_path()).unwrap(), future_raw);

    let fail_path = dir.path().join("fail.json");
    let fail_raw = br#"{"version":1,"value":{"count":4,"label":"old","steps":[]}}"#;
    fs::write(&fail_path, fail_raw).unwrap();
    let migrations = Migrations::new(2).step(2, |_| Err("bad state".into()));
    let doc2: Doc<Sample> = store.doc_with("fail", migrations).unwrap();
    assert_eq!(doc2.get(), Sample::default());
    assert_eq!(fs::read(doc2.broken_path()).unwrap(), fail_raw);
}

#[tokio::test]
async fn migrations_run_in_order() {
    let dir = TempDir::new().unwrap();
    let store = Store::new(dir.path(), Handle::current());

    let make_migrations = || {
        Migrations::new(3)
            .step(3, |mut v| {
                v["steps"].as_array_mut().unwrap().push(json!(3));
                let c = v["count"].as_u64().unwrap();
                v["count"] = json!(c * 10);
                Ok(v)
            })
            .step(1, |mut v| {
                v["steps"] = json!([1]);
                let c = v["count"].as_u64().unwrap();
                v["count"] = json!(c + 1);
                Ok(v)
            })
            .step(2, |mut v| {
                v["steps"].as_array_mut().unwrap().push(json!(2));
                let c = v["count"].as_u64().unwrap();
                v["count"] = json!(c + 2);
                Ok(v)
            })
    };

    let path = dir.path().join("mig.json");
    fs::write(
        &path,
        br#"{"version":0,"value":{"count":1,"label":"v0","steps":[]}}"#,
    )
    .unwrap();

    let doc: Doc<Sample> = store.doc_with("mig", make_migrations()).unwrap();
    assert_eq!(doc.get().steps, vec![1, 2, 3]);
    assert_eq!(doc.get().count, 40);

    let raw: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(raw["version"], 3);
    assert_eq!(raw["value"]["steps"], json!([1, 2, 3]));
    drop(doc);

    let reopened: Doc<Sample> = store.doc_with("mig", make_migrations()).unwrap();
    assert_eq!(reopened.get().steps, vec![1, 2, 3]);
    assert_eq!(reopened.get().count, 40);

    let partial = dir.path().join("partial.json");
    fs::write(
        &partial,
        br#"{"version":2,"value":{"count":3,"label":"v2","steps":[1,2]}}"#,
    )
    .unwrap();
    let doc2: Doc<Sample> = store.doc_with("partial", make_migrations()).unwrap();
    assert_eq!(doc2.get().steps, vec![1, 2, 3]);
    assert_eq!(doc2.get().count, 30);
}

#[tokio::test]
async fn old_zustand_format_imported_and_rewritten_as_new_format() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("sc-player.json");
    fs::write(
        &path,
        br#"{"state":{"count":5,"legacy_label":"old-player"},"version":3}"#,
    )
    .unwrap();

    let migrations = Migrations::new(4).step(4, |mut v| {
        let legacy = v
            .as_object_mut()
            .and_then(|o| o.remove("legacy_label"))
            .unwrap_or_else(|| json!(""));
        v["label"] = legacy;
        v["steps"] = json!([4]);
        Ok(v)
    });

    let doc: Doc<Sample> = Doc::open_with(
        dir.path(),
        "sc-player",
        DocOptions::with_migrations(migrations),
        Handle::current(),
    )
    .unwrap();
    assert_eq!(
        doc.get(),
        Sample {
            count: 5,
            label: "old-player".into(),
            steps: vec![4],
        }
    );

    let raw: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(raw["version"], 4);
    assert_eq!(raw["value"]["count"], 5);
    assert_eq!(raw["value"]["label"], "old-player");
    assert!(raw.get("state").is_none());

    let no_ver_path = dir.path().join("no-ver.json");
    fs::write(&no_ver_path, br#"{"state":{"count":2,"label":"v0"}}"#).unwrap();
    let no_ver_mig = Migrations::new(1).step(1, |mut v| {
        v["steps"] = json!([1]);
        Ok(v)
    });
    let doc2: Doc<Sample> = Doc::open_with(
        dir.path(),
        "no-ver",
        DocOptions::with_migrations(no_ver_mig),
        Handle::current(),
    )
    .unwrap();
    assert_eq!(doc2.get().count, 2);
    assert_eq!(doc2.get().steps, vec![1]);
}

#[test]
fn legacy_zustand_loader_handles_missing_valid_and_invalid() {
    let dir = TempDir::new().unwrap();
    let missing = dir.path().join("nope.json");
    let migrations = Migrations::new(2).step(2, |mut v| {
        v["label"] = json!("migrated");
        Ok(v)
    });

    let none: Option<Sample> = legacy::load_zustand_file(&missing, &migrations).unwrap();
    assert!(none.is_none());

    let valid = dir.path().join("old.json");
    fs::write(&valid, br#"{"state":{"count":8},"version":1}"#).unwrap();
    let loaded: Sample = legacy::load_zustand_file(&valid, &migrations)
        .unwrap()
        .unwrap();
    assert_eq!(loaded.count, 8);
    assert_eq!(loaded.label, "migrated");

    let extra_keys = br#"{"state":{"count":1},"version":1,"extra":true}"#;
    assert!(legacy::parse_zustand(extra_keys).is_err());
}

#[tokio::test]
async fn kv_doc_stores_json_values_and_imports_old_zustand_files() {
    let dir = TempDir::new().unwrap();
    let store = Store::new(dir.path(), Handle::current()).with_throttle(Duration::from_secs(60));

    let news_file = dir.path().join("news.json");
    fs::write(
        &news_file,
        br#"{"state":{"permanentlyDismissed":["n1","n2"]},"version":0}"#,
    )
    .unwrap();
    let news_migrations = Migrations::new(1).step(1, |v| {
        let items = v
            .get("permanentlyDismissed")
            .cloned()
            .unwrap_or_else(|| json!([]));
        Ok(json!({ "dismissed": items }))
    });

    let kv = store.kv("sc-kv").unwrap();
    assert!(kv.is_empty());
    assert!(
        kv.import_zustand_file("news", &news_file, &news_migrations)
            .unwrap()
    );
    assert!(
        !kv.import_zustand_file("news", &news_file, &news_migrations)
            .unwrap()
    );
    assert_eq!(kv.get("news"), Some(json!({ "dismissed": ["n1", "n2"] })));

    kv.set_as("search-history", &vec!["lofi", "ambient"])
        .unwrap();
    kv.set("star-moments", json!(["expiry:1:1"]));
    assert_eq!(kv.len(), 3);
    assert_eq!(kv.keys(), vec!["news", "search-history", "star-moments"]);
    assert_eq!(
        kv.get_as::<Vec<String>>("search-history").unwrap(),
        Some(vec!["lofi".to_string(), "ambient".to_string()])
    );
    assert_eq!(kv.remove("star-moments"), Some(json!(["expiry:1:1"])));
    assert_eq!(kv.remove("missing"), None);
    drop(kv);

    let reopened: Kv = store.kv("sc-kv").unwrap();
    assert_eq!(reopened.len(), 2);
    assert_eq!(
        reopened.get("news"),
        Some(json!({ "dismissed": ["n1", "n2"] }))
    );
    assert_eq!(
        reopened.get_as::<Vec<String>>("search-history").unwrap(),
        Some(vec!["lofi".to_string(), "ambient".to_string()])
    );

    reopened.clear();
    assert!(reopened.is_empty());
    reopened.flush().await.unwrap();
}

#[tokio::test]
async fn zero_throttle_writes_without_delay_and_creates_nested_root() {
    let dir = TempDir::new().unwrap();
    let nested = dir.path().join("a").join("b");
    let store = Store::new(&nested, Handle::current()).with_throttle(Duration::ZERO);
    let doc: Doc<Sample> = store.doc("instant").unwrap();
    doc.set(Sample {
        count: 11,
        label: "fast".into(),
        steps: vec![],
    });
    wait_clean(&doc, Duration::from_secs(2)).await;
    assert_eq!(doc.write_count(), 1);
    let raw: Value = serde_json::from_slice(&fs::read(doc.path()).unwrap()).unwrap();
    assert_eq!(raw["value"]["count"], 11);
}

#[test]
fn drop_flushes_from_non_tokio_thread() {
    let dir = TempDir::new().unwrap();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let store = Store::new(dir.path(), rt.handle().clone()).with_throttle(Duration::from_secs(60));
    let doc: Doc<Sample> = store.doc("sync-drop").unwrap();
    let path = doc.path().to_path_buf();
    doc.set(Sample {
        count: 77,
        label: "plain-thread".into(),
        steps: vec![],
    });
    drop(doc);

    let raw: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(raw["version"], 1);
    assert_eq!(raw["value"]["count"], 77);
    assert_eq!(raw["value"]["label"], "plain-thread");
}

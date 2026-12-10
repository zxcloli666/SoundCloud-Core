use std::time::Duration;

use sc_app::Change;
use serde_json::{Value, json};
use tokio::sync::broadcast::Receiver;

use super::Rig;

impl Rig {
    pub async fn until(&self, what: &str, check: impl Fn() -> bool) {
        let mut changes = self.changes();
        loop {
            if check() {
                return;
            }
            match tokio::time::timeout(Duration::from_secs(30), changes.recv()).await {
                Ok(_) => {}
                Err(_) => panic!("never settled: {what}"),
            }
        }
    }

    pub async fn status_is(&self, id: i64, status: &str) {
        self.until(&format!("track {id} is {status}"), || {
            self.entry(id)["status"] == status
        })
        .await;
    }

    pub async fn line_is(&self, line: Option<usize>) {
        let want = line.map_or(Value::Null, |line| json!(line));
        self.until(&format!("the active line is {line:?}"), || {
            self.active()["line"] == want
        })
        .await;
    }

    pub async fn notice(&self, changes: &mut Receiver<Change>) -> Value {
        loop {
            match tokio::time::timeout(Duration::from_secs(30), changes.recv()).await {
                Ok(Ok(Change::Event(event))) if &*event.name == "lyrics.notice" => {
                    return Value::clone(&event.payload);
                }
                Ok(_) => {}
                Err(_) => panic!("no notice came"),
            }
        }
    }

    pub async fn hits_of(
        &self,
        method: &str,
        path: &str,
        count: usize,
    ) -> Vec<sc_api::testing::Hit> {
        let found = || {
            self.server
                .hits()
                .into_iter()
                .filter(|hit| hit.method == method && hit.path == path)
                .collect::<Vec<_>>()
        };
        let waiting = async {
            while found().len() < count {
                tokio::task::yield_now().await;
            }
        };
        if tokio::time::timeout(Duration::from_secs(30), waiting)
            .await
            .is_err()
        {
            panic!("never settled: {count} {method} {path}");
        }
        found()
    }
}

pub fn writes(changes: &mut Receiver<Change>, key: &str) -> usize {
    std::iter::from_fn(|| changes.try_recv().ok())
        .filter(|change| matches!(change, Change::Slice(slice) if &*slice.key == key))
        .count()
}

pub fn notices(changes: &mut Receiver<Change>) -> Vec<Value> {
    std::iter::from_fn(|| changes.try_recv().ok())
        .filter_map(|change| match change {
            Change::Event(event) if &*event.name == "lyrics.notice" => {
                Some(Value::clone(&event.payload))
            }
            _ => None,
        })
        .collect()
}

use crate::common;

use std::sync::Arc;

use sc_app::{App, Slice};
use sc_rpc::RpcError;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use ts_rs::TS;

#[derive(Clone, Default, Serialize, TS)]
struct Volume {
    level: u32,
}

#[derive(Deserialize, TS)]
struct SetVolume {
    level: u32,
}

struct Mixer {
    volume: Slice<Volume>,
}

async fn set_volume(app: App, args: SetVolume) -> Result<(), RpcError> {
    app.state::<Mixer>()
        .volume
        .set(Volume { level: args.level });
    Ok(())
}

fn mixer(app: &mut sc_app::Builder) {
    let volume = app.slice("mixer.volume", Volume { level: 50 });
    app.provide(Mixer { volume });
    app.method("mixer.set_volume", set_volume);
}

#[tokio::test]
async fn a_module_owns_its_slice_and_methods() {
    let app = common::builder(&Arc::default()).module(mixer).build();
    let before = app.snapshot(&["mixer.volume".into()]).slices[0].clone();
    assert_eq!(*before.value, json!({ "level": 50 }));
    app.dispatch("mixer.set_volume", json!({ "level": 80 }))
        .await
        .unwrap();
    let after = app.store().get("mixer.volume").unwrap();
    assert_eq!(*after.value, json!({ "level": 80 }));
    assert!(after.version > before.version);
    assert_eq!(app.state::<Mixer>().volume.get().level, 80);
    assert!(app.has_method("app.info"));
    assert_eq!(
        app.dispatch("mixer.set_volume", Value::Null)
            .await
            .unwrap_err()
            .code,
        RpcError::BAD_ARGS
    );
}

#[tokio::test]
#[should_panic(expected = "is not provided")]
async fn missing_state_panics() {
    let app = common::builder(&Arc::default()).build();
    app.state::<Mixer>();
}

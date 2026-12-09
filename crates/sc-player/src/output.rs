use std::sync::{Arc, Weak};

use sc_app::{App, Builder, Slice};
use sc_audio::{Engine, Event, OutputDevice};
use sc_rpc::RpcError;
use sc_store::Doc;
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast::error::RecvError;
use tokio::task::AbortHandle;
use ts_rs::TS;

use crate::player::Player;

pub const OUTPUT_KEY: &str = "player.output";

const DOC_NAME: &str = "output";

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PlayerSink {
    pub name: String,
    pub description: String,
    pub is_default: bool,
    pub is_active: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PlayerOutput {
    pub devices: Vec<PlayerSink>,
    pub selected: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerOutputSet {
    pub device: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Chosen {
    device: Option<String>,
}

#[derive(Clone)]
struct Output(Arc<Inner>);

struct Inner {
    engine: Engine,
    view: Slice<PlayerOutput>,
    doc: Doc<Chosen>,
}

pub(crate) fn bind(
    app: &mut Builder,
    player: &Player,
    engine: &Engine,
) -> Result<AbortHandle, sc_store::Error> {
    let doc = player.0.store.doc::<Chosen>(DOC_NAME)?;
    let output = Output(Arc::new(Inner {
        engine: engine.clone(),
        view: app.slice(OUTPUT_KEY, PlayerOutput::default()),
        doc,
    }));
    app.provide(output.clone());
    app.method("output.list", |app: App, _: ()| async move {
        let output = app.state::<Output>();
        output.refresh().await;
        Ok::<_, RpcError>(output.0.view.get())
    })
    .method("output.set", |app: App, args: PlayerOutputSet| async move {
        app.state::<Output>().set(args.device).await
    });
    let events = engine.subscribe();
    let weak = Arc::downgrade(&output.0);
    let task = app
        .runtime()
        .spawn(async move {
            if let Some(output) = weak.upgrade().map(Output) {
                output.restore().await;
            }
            watch(weak, events).await;
        })
        .abort_handle();
    Ok(task)
}

async fn watch(weak: Weak<Inner>, mut events: tokio::sync::broadcast::Receiver<Event>) {
    loop {
        match events.recv().await {
            Ok(Event::DeviceLost | Event::DeviceRestored | Event::DefaultOutputChanged { .. })
            | Err(RecvError::Lagged(_)) => {
                let Some(output) = weak.upgrade().map(Output) else {
                    return;
                };
                output.refresh().await;
            }
            Ok(_) => {}
            Err(RecvError::Closed) => return,
        }
    }
}

impl Output {
    async fn restore(&self) {
        if let Some(name) = self.0.doc.get().device {
            self.0.engine.follow_default_output(false);
            if let Err(error) = self.0.engine.set_output_device(Some(name.clone())).await {
                tracing::warn!("[Output] the saved device '{name}' is not available: {error}");
            }
        }
        self.refresh().await;
        let pinned = self.0.view.read(|view| view.selected.is_some());
        self.0.engine.follow_default_output(!pinned);
    }

    async fn set(&self, device: Option<String>) -> Result<(), RpcError> {
        let engine = &self.0.engine;
        engine.follow_default_output(device.is_none());
        let switched = engine.set_output_device(device.clone()).await;
        self.refresh().await;
        match switched {
            Ok(()) => {
                self.0.doc.set(Chosen { device });
                if let Err(error) = self.0.doc.flush().await {
                    tracing::warn!("[Output] the choice was not saved: {error}");
                }
                Ok(())
            }
            Err(error) => {
                let pinned = self.0.view.read(|view| view.selected.is_some());
                engine.follow_default_output(!pinned);
                Err(RpcError::new("output_failed", error.to_string()))
            }
        }
    }

    async fn refresh(&self) {
        let Ok(devices) = self.0.engine.output_devices().await else {
            return;
        };
        let view = PlayerOutput::of(devices);
        if self.0.view.read(|known| *known != view) {
            self.0.view.set(view);
        }
    }
}

impl PlayerOutput {
    fn of(devices: Vec<OutputDevice>) -> Self {
        let selected = devices
            .iter()
            .find(|device| device.is_active)
            .map(|device| device.name.clone());
        let devices = devices
            .into_iter()
            .map(|device| PlayerSink {
                name: device.name,
                description: device.description,
                is_default: device.is_default,
                is_active: device.is_active,
            })
            .collect();
        Self { devices, selected }
    }
}

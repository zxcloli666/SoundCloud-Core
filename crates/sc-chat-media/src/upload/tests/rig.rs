use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sc_chat::api::{Api, Identity};
use sc_chat::channel::Channel;
use sc_chat::crypto::DeviceKeys;
use sc_chat::outbox::{Outbox, OutboxItem};
use sc_chat::sc_chat_wire::prost::Message as _;
use sc_chat::sc_chat_wire::proto::Envelope;
use sc_chat::store::{MediaUpload, Store};
use sc_chat::testkit::TestClock;
use sc_chat::{
    ChatError, ConvId, ConversationKind, CoreEvent, Events, Millis, RichText, SendInput,
};
use sc_net::wreq::Client;
use sc_net::{Edge, Hop, Tier};
use tempfile::TempDir;
use tokio::sync::{broadcast, watch};
use tokio::task::JoinHandle;
use uuid::Uuid;

use super::fixtures;
use super::world::{self, World};
use crate::cache::MediaCache;
use crate::testing::chat::TestChat;
pub use crate::testing::net::pro;
use crate::testing::png;
use crate::upload::UploadChange;
use crate::upload::delete_queue::{DeleteQueue, Slot};
use crate::upload::engine::Uploads;
use crate::wire::{Routes, Wire};

pub const START: Millis = 1_762_200_000_000;
const MASTER: [u8; 32] = [7; 32];
const WAIT: Duration = Duration::from_secs(60);

#[derive(Clone)]
pub enum Path {
    Relay(String),
    Pro(String),
}

struct Feed {
    uploads: Arc<Uploads>,
    pulse: Arc<watch::Sender<u64>>,
}

impl Events for Feed {
    fn emit(&self, event: CoreEvent) {
        if let CoreEvent::MediaUploads(event) = event {
            self.uploads.states().apply(&event);
        }
        self.pulse.send_modify(|pulses| *pulses += 1);
    }
}

pub struct Rig {
    pub world: Arc<World>,
    pub dir: PathBuf,
    pub chat: Arc<TestChat>,
    pub clock: Arc<TestClock>,
    pub uploads: Arc<Uploads>,
    pub cache: Arc<MediaCache>,
    pub conversation: ConvId,
    pub pulse: Arc<watch::Sender<u64>>,
    temp: Arc<TempDir>,
    paths: Arc<Mutex<Vec<Path>>>,
    driver: Option<JoinHandle<()>>,
    changes: Mutex<broadcast::Receiver<UploadChange>>,
    errors: Mutex<Vec<(Uuid, ChatError)>>,
}

impl Rig {
    pub fn new(kind: ConversationKind) -> Self {
        let pulse = Arc::new(watch::Sender::new(0));
        let world = World::start(pulse.clone());
        let temp = Arc::new(tempfile::tempdir().unwrap());
        let conversation = Uuid::new_v4();
        let rig = Self::open(
            world,
            temp,
            conversation,
            Arc::default(),
            Arc::new(TestClock::at(START)),
            pulse,
        );
        let store = rig.store();
        store.set_me("100").unwrap();
        store
            .put_conversations(&[fixtures::summary(conversation, kind)])
            .unwrap();
        rig
    }

    fn open(
        world: Arc<World>,
        temp: Arc<TempDir>,
        conversation: ConvId,
        paths: Arc<Mutex<Vec<Path>>>,
        clock: Arc<TestClock>,
        pulse: Arc<watch::Sender<u64>>,
    ) -> Self {
        let dir = temp.path().to_path_buf();
        let chat = Arc::new(TestChat::default());
        *chat.account.lock().unwrap() = Some("100".into());
        let fake = Arc::new(world::Api(world.clone()));
        let api = Arc::new(Api::with_exchange(
            Arc::new(Channel::new(clock.clone())),
            fake.clone(),
            fake,
        ));
        *chat.api.lock().unwrap() = Some(api.clone());
        api.set_identity(Some(Identity {
            session_id: "session".into(),
            device_id: Uuid::new_v4(),
            keys: Arc::new(DeviceKeys::generate().unwrap()),
        }));
        let cache = Arc::new(MediaCache::open(&dir));
        let uploads = Arc::new(Uploads::new(
            api,
            chat.clone(),
            clock.clone(),
            wire(paths.clone()),
            cache.clone(),
        ));
        let rig = Self {
            world,
            dir,
            chat,
            clock,
            changes: Mutex::new(uploads.states().subscribe()),
            uploads,
            cache,
            conversation,
            pulse,
            temp,
            paths,
            driver: None,
            errors: Mutex::new(Vec::new()),
        };
        rig.open_store();
        rig
    }

    fn open_store(&self) -> Arc<Store> {
        let store = Arc::new(Store::open(&self.dir.join("chat.db"), &MASTER).unwrap());
        store.watch_uploads(Some(Arc::new(Feed {
            uploads: self.uploads.clone(),
            pulse: self.pulse.clone(),
        })));
        *self.chat.store.lock().unwrap() = Some(store.clone());
        store
    }

    pub fn route(&self, paths: Vec<Path>) {
        *self.paths.lock().unwrap() = paths;
    }

    pub fn relays(&self) {
        self.route(vec![Path::Relay(self.world.s3.clone())]);
    }

    pub fn restart(mut self) -> Self {
        self.stop();
        let (world, temp) = (self.world.clone(), self.temp.clone());
        let (clock, pulse) = (self.clock.clone(), self.pulse.clone());
        Self::open(
            world,
            temp,
            self.conversation,
            self.paths.clone(),
            clock,
            pulse,
        )
    }

    pub fn store(&self) -> Arc<Store> {
        self.chat.store.lock().unwrap().clone().unwrap()
    }

    pub fn sign_in(&self, me: &str) {
        let store = self.open_store();
        store.set_me(me).unwrap();
        store
            .put_conversations(&[fixtures::summary(
                self.conversation,
                ConversationKind::Group,
            )])
            .unwrap();
        self.act_as(me);
    }

    pub fn act_as(&self, account: &str) {
        *self.chat.account.lock().unwrap() = Some(account.into());
    }

    pub fn queue_deletes(&self, account: &str, media: &[Uuid]) {
        DeleteQueue::new(&self.dir)
            .add(&Slot::Account(account.into()), media)
            .unwrap();
    }

    pub fn queued_deletes(&self, account: &str) -> Vec<Uuid> {
        DeleteQueue::new(&self.dir).read(&Slot::Account(account.into()))
    }

    pub fn run(&mut self) {
        self.driver = Some(tokio::spawn(self.uploads.clone().run()));
    }

    pub fn stop(&mut self) {
        if let Some(driver) = self.driver.take() {
            driver.abort();
        }
    }

    pub fn now(&self) -> Millis {
        use sc_chat::Clock;
        self.clock.now_ms()
    }

    pub fn advance(&self, ms: Millis) {
        self.clock.advance(ms as u64);
    }

    pub fn image(&self, seed: u64) -> String {
        let path = self.dir.join(format!("source-{seed}.png"));
        std::fs::write(&path, png::noisy(720, 540, seed)).unwrap();
        path.to_string_lossy().into_owned()
    }

    pub fn uploads(&self) -> Vec<MediaUpload> {
        self.store().uploads().unwrap()
    }

    pub fn upload_files(&self) -> Vec<PathBuf> {
        let kept = [
            crate::upload::delete_queue::DELETES,
            crate::upload::state::ERRORS,
        ];
        std::fs::read_dir(self.dir.join("uploads"))
            .map(|entries| {
                entries
                    .filter_map(|entry| Some(entry.ok()?.path()))
                    .filter(|path| {
                        !kept.contains(&path.file_name().unwrap().to_string_lossy().as_ref())
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn post(&self, text: &str) -> SendInput {
        SendInput {
            conversation_id: self.conversation,
            client_id: None,
            text: RichText {
                text: text.into(),
                spans: Vec::new(),
            },
            reply_to: None,
            embeds: Vec::new(),
            forward: None,
        }
    }

    pub fn outbox(&self) -> Vec<OutboxItem> {
        Outbox::new(self.store()).due(Millis::MAX, 100).unwrap()
    }

    pub fn due(&self) -> Vec<OutboxItem> {
        Outbox::new(self.store()).due(self.now(), 100).unwrap()
    }

    pub async fn until(&self, what: &str, done: impl Fn(&Rig) -> bool) {
        let mut pulse = self.pulse.subscribe();
        let mut idle = self.uploads.idle();
        let mut changes = self.uploads.states().subscribe();
        let waiting = async {
            loop {
                if done(self) {
                    return;
                }
                tokio::select! {
                    _ = pulse.changed() => {}
                    _ = idle.changed() => {}
                    _ = changes.recv() => {}
                }
            }
        };
        if tokio::time::timeout(WAIT, waiting).await.is_err() {
            let calls = self.world.with(|state| state.calls.clone());
            panic!(
                "timed out waiting for {what}: {:?} {calls:?} {:?}",
                self.uploads(),
                self.reported()
            );
        }
    }

    pub async fn until_task(&self, what: &str, done: impl Fn(&Self) -> bool) {
        let waiting = async {
            while !done(self) {
                tokio::task::yield_now().await;
            }
        };
        if tokio::time::timeout(WAIT, waiting).await.is_err() {
            panic!("timed out waiting for {what}");
        }
    }

    pub async fn settled(&self) {
        let mut idle = self.uploads.idle();
        for _ in 0..2 {
            idle.borrow_and_update();
            self.uploads.kick();
            tokio::time::timeout(WAIT, idle.changed())
                .await
                .unwrap()
                .unwrap();
        }
    }

    fn reported(&self) -> Vec<(Uuid, ChatError)> {
        let mut changes = self.changes.lock().unwrap();
        let mut errors = self.errors.lock().unwrap();
        while let Ok(change) = changes.try_recv() {
            if let UploadChange::Set { status } = change
                && let Some(error) = status.error
                && errors.last() != Some(&(status.id, error.clone()))
            {
                errors.push((status.id, error));
            }
        }
        errors.clone()
    }

    pub fn no_errors(&self) -> bool {
        self.reported().is_empty()
    }

    pub async fn errors(&self, count: usize) -> Vec<(Uuid, ChatError)> {
        self.until(&format!("{count} reported errors"), |rig| {
            rig.reported().len() >= count
        })
        .await;
        self.reported()
    }
}

pub fn envelope(item: &OutboxItem) -> Envelope {
    Envelope::decode(item.envelope.as_slice()).unwrap()
}

fn wire(paths: Arc<Mutex<Vec<Path>>>) -> Wire {
    let http = Client::builder().no_proxy().build().unwrap();
    let nowhere: Routes = Arc::new(|_| Vec::new());
    Wire::routed(Edge::default(), pro(), http, routes(paths), nowhere)
}

fn routes(paths: Arc<Mutex<Vec<Path>>>) -> Routes {
    Arc::new(move |url: &str| {
        paths
            .lock()
            .unwrap()
            .iter()
            .map(|path| match path {
                Path::Relay(via) => Hop {
                    url: via_s3(url, via),
                    tier: Tier::Relay,
                    origin: String::new(),
                },
                Path::Pro(node) => Hop {
                    url: node.clone(),
                    tier: Tier::Pro,
                    origin: String::new(),
                },
            })
            .collect()
    })
}

fn via_s3(url: &str, via: &str) -> String {
    let (_, rest) = url.split_once("://").unwrap_or(("", url));
    let (_, path) = rest.split_once('/').unwrap_or((rest, ""));
    format!("{via}/{path}")
}

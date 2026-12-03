mod ops;

use std::path::PathBuf;
use std::sync::{Arc, Mutex, Weak};

use sc_chat::api::{Api, Identity};
use sc_chat::channel::Channel;
use sc_chat::crypto::DeviceKeys;
use sc_chat::store::Store;
use sc_chat::testkit::TestClock;
use sc_chat::{ChatError, ConvId, ConversationKind, CoreEvent, Events, Millis};
use tempfile::TempDir;
use tokio::sync::{broadcast, watch};
use tokio::task::JoinHandle;
use uuid::Uuid;

pub use self::ops::envelope;
use self::ops::wire;
use super::fixtures;
use super::world::{self, World};
use crate::cache::MediaCache;
use crate::testing::chat::TestChat;
pub use crate::testing::net::pro;
use crate::upload::UploadChange;
use crate::upload::delete_queue::{DeleteQueue, Slot};
use crate::upload::engine::Uploads;

pub const START: Millis = 1_762_200_000_000;
const MASTER: [u8; 32] = [7; 32];

#[derive(Clone)]
pub enum Path {
    Relay(String),
    Pro(String),
}

struct Feed {
    uploads: Weak<Uploads>,
    pulse: Arc<watch::Sender<u64>>,
}

impl Events for Feed {
    fn emit(&self, event: CoreEvent) {
        if let CoreEvent::MediaUploads(event) = event
            && let Some(uploads) = self.uploads.upgrade()
        {
            uploads.states().apply(&event);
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
    paths: Arc<Mutex<Vec<Path>>>,
    driver: Option<JoinHandle<()>>,
    changes: Mutex<broadcast::Receiver<UploadChange>>,
    errors: Mutex<Vec<(Uuid, ChatError)>>,
    temp: Arc<TempDir>,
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
            paths,
            driver: None,
            errors: Mutex::new(Vec::new()),
            temp,
        };
        rig.open_store();
        rig
    }

    fn open_store(&self) -> Arc<Store> {
        let store = Arc::new(Store::open(&self.dir.join("chat.db"), &MASTER).unwrap());
        store.watch_uploads(Some(Arc::new(Feed {
            uploads: Arc::downgrade(&self.uploads),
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
        let uploads = self.uploads.clone();
        let temp = self.temp.clone();
        self.driver = Some(tokio::spawn(async move {
            let _keep_dir = temp;
            uploads.run().await;
        }));
    }

    pub fn stop(&mut self) {
        if let Some(driver) = self.driver.take() {
            driver.abort();
        }
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        self.stop();
        if let Ok(mut store) = self.chat.store.lock() {
            *store = None;
        }
    }
}

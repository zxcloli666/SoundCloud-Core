use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use sc_chat::api::{Api, Identity};
use sc_chat::channel::Channel;
use sc_chat::crypto::DeviceKeys;
use sc_chat::media::prepare_image;
use sc_chat::sc_chat_wire::proto::Attachment;
use sc_chat::testkit::TestClock;
use sc_chat::{ChatResult, ConvId};
use sc_net::{Edge, Hop, Tier};
use tokio::sync::broadcast;
use uuid::Uuid;

use super::super::{Downloads, Fetched, Gone, MediaPhase, MediaStatus, Part};
use super::world::{self, World};
use crate::cache::{CAP, MediaCache};
use crate::testing::chat::TestChat;
use crate::testing::net::pro;
use crate::wire::{Routes, Wire};

pub struct Media {
    pub attachment: Attachment,
    pub image_id: Uuid,
    pub thumb_id: Uuid,
    pub image: Vec<u8>,
    pub thumb: Vec<u8>,
}

pub struct Rig {
    pub world: Arc<World>,
    pub api: Arc<Api>,
    pub dir: PathBuf,
    pub cache: Arc<MediaCache>,
    pub downloads: Arc<Downloads>,
    pub conversation: ConvId,
    notices: Mutex<(broadcast::Receiver<MediaStatus>, Vec<MediaStatus>)>,
    hops: Arc<Mutex<Vec<String>>>,
}

impl Rig {
    pub fn new() -> Self {
        Self::capped(CAP)
    }

    pub fn capped(cap: u64) -> Self {
        let world = World::start();
        let dir = std::env::temp_dir().join(format!("chat-download-{}", Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let cache = Arc::new(MediaCache::with_cap(&dir, cap));
        let hops = Arc::new(Mutex::new(vec![world.s3.clone()]));
        let fake = Arc::new(world::Api(world.clone()));
        let api = Api::with_exchange(
            Arc::new(Channel::new(Arc::new(TestClock::at(1_762_200_000_000)))),
            fake.clone(),
            fake,
        );
        api.set_identity(Some(Identity {
            session_id: "session".into(),
            device_id: Uuid::new_v4(),
            keys: Arc::new(DeviceKeys::generate().unwrap()),
        }));
        let api = Arc::new(api);
        let http = sc_net::wreq::Client::builder()
            .no_proxy()
            .connect_timeout(std::time::Duration::from_millis(200))
            .build()
            .unwrap();
        let nowhere: Routes = Arc::new(|_| Vec::new());
        let wire = Wire::routed(
            Edge::default(),
            pro(),
            http,
            nowhere,
            routes(world.s3.clone(), hops.clone()),
        );
        let downloads = Arc::new(
            Downloads::new(
                api.clone(),
                Arc::new(TestChat::default()),
                cache.clone(),
                wire,
            )
            .with_retry_delays(vec![10, 20]),
        );
        let notices = Mutex::new((downloads.states().subscribe(), Vec::new()));
        Self {
            world,
            api,
            dir,
            cache,
            downloads,
            conversation: Uuid::new_v4(),
            notices,
            hops,
        }
    }

    pub fn route(&self, via: &[&str]) {
        *self.hops.lock().unwrap() = via.iter().map(|via| via.to_string()).collect();
    }

    pub fn media(&self, seed: u64) -> Media {
        let prepared = prepare_image(&noisy(640, 480, seed)).unwrap();
        let image_id = Uuid::new_v4();
        let thumb_id = Uuid::new_v4();
        let mut attachment = prepared.attachment;
        attachment.media_id = image_id.to_string();
        if let Some(thumb) = attachment.thumb.as_mut() {
            thumb.media_id = thumb_id.to_string();
        }
        Media {
            attachment,
            image_id,
            thumb_id,
            image: prepared.image,
            thumb: prepared.thumb,
        }
    }

    pub fn uploaded(&self, seed: u64) -> Media {
        let media = self.media(seed);
        self.world.store(media.image_id, media.image.clone());
        self.world.store(media.thumb_id, media.thumb.clone());
        media
    }

    pub async fn load(&self, media: &Media, part: Part) -> ChatResult<Fetched> {
        self.downloads
            .fetch(
                self.conversation,
                media.image_id,
                media.attachment.clone(),
                part,
            )
            .await
    }

    pub fn notices(&self) -> Vec<MediaStatus> {
        let mut seen = self.notices.lock().unwrap();
        while let Ok(status) = seen.0.try_recv() {
            if matches!(status.phase, MediaPhase::Deleted | MediaPhase::Lost) {
                seen.1.push(status);
            }
        }
        seen.1.clone()
    }

    pub fn refused_notices(&self) -> Vec<MediaStatus> {
        self.notices()
            .into_iter()
            .map(|notice| {
                let retry_in = notice.retry_in_ms.expect("a refusal tells when it lapses");
                assert!(retry_in > 0 && retry_in <= 600_000, "{retry_in}");
                MediaStatus {
                    retry_in_ms: None,
                    ..notice
                }
            })
            .collect()
    }

    pub fn told(&self, media: &Media, gone: Gone) -> MediaStatus {
        let phase = match gone {
            Gone::Deleted => MediaPhase::Deleted,
            Gone::Lost => MediaPhase::Lost,
        };
        MediaStatus {
            conversation_id: self.conversation,
            media_id: media.image_id,
            phase,
            full_phase: Some(phase),
            retry_in_ms: None,
        }
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

pub fn shown(fetched: &Fetched) -> &'static str {
    match fetched {
        Fetched::Image(picture) => {
            assert!(!picture.bytes.is_empty());
            picture.mime
        }
        Fetched::Deleted => "deleted",
        Fetched::Lost => "lost",
    }
}

pub use crate::testing::png::noisy;

fn routes(s3: String, hops: Arc<Mutex<Vec<String>>>) -> Routes {
    Arc::new(move |url: &str| {
        hops.lock()
            .unwrap()
            .iter()
            .map(|via| Hop {
                url: url.replacen(&s3, via, 1),
                tier: Tier::Relay,
                origin: String::new(),
            })
            .collect()
    })
}

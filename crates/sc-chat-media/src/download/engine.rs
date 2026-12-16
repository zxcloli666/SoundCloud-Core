use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use sc_chat::api::Api;
use sc_chat::media::MediaWorker;
use sc_chat::sc_chat_wire::proto::Attachment;
use sc_chat::{ChatError, ChatResult, ConvId};
use tokio::sync::watch;
use uuid::Uuid;

use super::flight::Flights;
use super::get::{self, Got};
use super::object::Object;
use super::open::{self, Opened};
use super::refused::Refused;
use super::signed::{Link, Signer};
use super::state::{DownloadStates, MediaPhase};
use super::{Fetched, Gone, Part};
use crate::cache::MediaCache;
use crate::chat::Chat;
use crate::wire::Wire;

type Key = (ConvId, Uuid, Part);

const UPLOADS: &str = "uploads";
const RETRY_DELAYS_MS: [u64; 2] = [700, 2_200];

pub struct Downloads {
    pub(super) cache: Arc<MediaCache>,
    pub(super) worker: MediaWorker,
    pub(super) uploads: PathBuf,
    pub(super) signer: Arc<Signer>,
    pub(super) chat: Arc<dyn Chat>,
    wire: Wire,
    states: Arc<DownloadStates>,
    refused: Refused,
    flights: Flights<Key, ChatResult<Fetched>>,
    stopped: watch::Sender<u64>,
    retry_delays_ms: Vec<u64>,
}

enum Remote {
    Body(Vec<u8>),
    Gone(Gone),
    Denied,
    Missing,
    Refused,
}

impl Downloads {
    pub fn new(api: Arc<Api>, chat: Arc<dyn Chat>, cache: Arc<MediaCache>, wire: Wire) -> Self {
        Self {
            uploads: cache.chat_dir().join(UPLOADS),
            cache,
            worker: MediaWorker::default(),
            signer: Arc::new(Signer::new(api)),
            chat,
            wire,
            states: Arc::new(DownloadStates::default()),
            refused: Refused::default(),
            flights: Flights::default(),
            stopped: watch::Sender::new(0),
            retry_delays_ms: RETRY_DELAYS_MS.to_vec(),
        }
    }

    #[cfg(test)]
    pub(crate) fn with_retry_delays(mut self, delays_ms: Vec<u64>) -> Self {
        self.retry_delays_ms = delays_ms;
        self
    }

    pub fn states(&self) -> &Arc<DownloadStates> {
        &self.states
    }

    pub async fn halt(&self) {
        self.stopped.send_modify(|epoch| *epoch += 1);
        self.signer.clear();
        self.refused.clear();
        self.states.clear();
    }

    pub async fn fetch(
        self: &Arc<Self>,
        conversation_id: ConvId,
        media_id: Uuid,
        attachment: Attachment,
        part: Part,
    ) -> ChatResult<Fetched> {
        let Some(object) = Object::of(conversation_id, attachment, part) else {
            return Ok(self.tell_part(conversation_id, media_id, part, Fetched::Lost));
        };
        let this = self.clone();
        let key = (conversation_id, media_id, object.part);
        let quiet = object.part == Part::Motion;
        let mut stopped = self.stopped.subscribe();
        self.flights
            .run(key, async move {
                if !quiet {
                    this.states.set_part(
                        conversation_id,
                        media_id,
                        object.part,
                        MediaPhase::Loading,
                        None,
                    );
                }
                let fetched = this.fetch_with_retry(&object, &mut stopped).await;
                let fetched = match fetched {
                    Ok(fetched) => fetched,
                    Err(error) => {
                        if !quiet && error != ChatError::NotReady {
                            this.states.set_part(
                                conversation_id,
                                media_id,
                                object.part,
                                MediaPhase::Failed,
                                None,
                            );
                        }
                        return Err(error);
                    }
                };
                Ok::<_, ChatError>(match (quiet, fetched) {
                    (true, Fetched::Lost) => Fetched::Lost,
                    (_, fetched) => this.tell_part(conversation_id, media_id, object.part, fetched),
                })
            })
            .await
            .unwrap_or(Err(ChatError::Internal))
    }

    async fn fetch_with_retry(
        &self,
        object: &Object,
        stopped: &mut watch::Receiver<u64>,
    ) -> ChatResult<Fetched> {
        let mut attempt = 0usize;
        loop {
            let res = tokio::select! {
                fetched = self.fetch_once(object) => fetched,
                _ = stopped.changed() => return Err(ChatError::NotReady),
            };
            match res {
                Ok(fetched) => return Ok(fetched),
                Err(error)
                    if matches!(error, ChatError::Offline | ChatError::Busy { .. })
                        && attempt < self.retry_delays_ms.len() =>
                {
                    let delay = self.retry_delays_ms[attempt];
                    attempt += 1;
                    tokio::select! {
                        _ = tokio::time::sleep(Duration::from_millis(delay)) => {}
                        _ = stopped.changed() => return Err(ChatError::NotReady),
                    }
                }
                Err(error) => return Err(error),
            }
        }
    }

    pub fn tell(&self, conversation_id: ConvId, media_id: Uuid, fetched: Fetched) -> Fetched {
        self.tell_part(conversation_id, media_id, Part::Image, fetched)
    }

    fn tell_part(
        &self,
        conversation_id: ConvId,
        media_id: Uuid,
        part: Part,
        fetched: Fetched,
    ) -> Fetched {
        let (phase, retry_in) = match fetched {
            Fetched::Deleted => (MediaPhase::Deleted, None),
            Fetched::Lost => (MediaPhase::Lost, self.refused.left(media_id)),
            Fetched::Image(_) => (MediaPhase::Ready, None),
        };
        let retry_in_ms = retry_in.map(|left| u64::try_from(left.as_millis()).unwrap_or(u64::MAX));
        self.states
            .set_part(conversation_id, media_id, part, phase, retry_in_ms);
        fetched
    }

    pub fn forget(&self, media_id: Uuid) {
        self.refused.forget(media_id);
        self.states.forget(media_id);
    }

    async fn fetch_once(&self, object: &Object) -> ChatResult<Fetched> {
        if let Some(cipher) = self.cached(object).await {
            match self.open(object, cipher).await {
                Opened::Image(picture) => return Ok(Fetched::Image(picture)),
                Opened::Busy => return Err(busy()),
                Opened::Bad => self.drop_part(object).await,
            }
        }
        if self.refused.holds(object.media_id, object.part) {
            return Ok(Fetched::Lost);
        }
        let cipher = match self.download(object).await? {
            Remote::Body(cipher) => cipher,
            Remote::Gone(gone) => return Ok(self.gone(object, gone).await),
            Remote::Denied => return Ok(Fetched::Deleted),
            Remote::Missing => {
                self.drop_part(object).await;
                return Ok(Fetched::Lost);
            }
            Remote::Refused => {
                self.refused.mark(object.media_id, object.part);
                return Ok(Fetched::Lost);
            }
        };
        self.keep(object, cipher.clone()).await;
        match self.open(object, cipher).await {
            Opened::Image(picture) => Ok(Fetched::Image(picture)),
            Opened::Busy => Err(busy()),
            Opened::Bad => {
                self.drop_part(object).await;
                self.refused.mark(object.media_id, object.part);
                Ok(Fetched::Lost)
            }
        }
    }

    async fn download(&self, object: &Object) -> ChatResult<Remote> {
        let mut renewed = false;
        loop {
            let link = self
                .signer
                .link(object.conversation_id, object.remote_id, renewed)
                .await;
            let url = match link {
                Ok(Link::Url(url)) => url,
                Ok(Link::Deleted) => return Ok(Remote::Gone(Gone::Deleted)),
                Err(ChatError::NotMember | ChatError::NotFound) => return Ok(Remote::Denied),
                Ok(Link::Lost) => return Ok(Remote::Gone(Gone::Lost)),
                Err(error) => return Err(retryable(error)),
            };
            let hops = self.wire.get_hops(&url);
            match get::get(&self.wire, &hops, object.expect()).await {
                Got::Body(cipher) => return Ok(Remote::Body(cipher)),
                Got::Missing | Got::Unsigned if !renewed => renewed = true,
                Got::Missing => return Ok(Remote::Missing),
                Got::Refused => return Ok(Remote::Refused),
                Got::Unsigned | Got::Broken => return Err(ChatError::Offline),
            }
        }
    }

    async fn open(&self, object: &Object, cipher: Vec<u8>) -> Opened {
        let attachment = object.attachment.clone();
        open::sealed(self.worker.clone(), cipher, attachment, object.part).await
    }

    async fn cached(&self, object: &Object) -> Option<Vec<u8>> {
        let cache = self.cache.clone();
        let (media_id, part) = (object.media_id, object.part);
        tokio::task::spawn_blocking(move || cache.get(media_id, part))
            .await
            .ok()?
            .ok()?
    }

    async fn keep(&self, object: &Object, cipher: Vec<u8>) {
        let cache = self.cache.clone();
        let (media_id, part) = (object.media_id, object.part);
        let _ = tokio::task::spawn_blocking(move || cache.put(media_id, part, &cipher)).await;
    }

    async fn drop_part(&self, object: &Object) {
        let cache = self.cache.clone();
        let (media_id, part) = (object.media_id, object.part);
        let _ = tokio::task::spawn_blocking(move || cache.drop_part(media_id, part)).await;
    }

    async fn gone(&self, object: &Object, gone: Gone) -> Fetched {
        if object.part == Part::Motion && gone == Gone::Lost {
            self.drop_part(object).await;
            return Fetched::Lost;
        }
        let cache = self.cache.clone();
        let media_id = object.media_id;
        let _ = tokio::task::spawn_blocking(move || cache.forget(media_id)).await;
        match gone {
            Gone::Deleted => Fetched::Deleted,
            Gone::Lost => Fetched::Lost,
        }
    }
}

fn retryable(error: ChatError) -> ChatError {
    match error {
        ChatError::NotReady
        | ChatError::ReloginRequired
        | ChatError::DeviceRevoked
        | ChatError::Invalid => error,
        _ => ChatError::Offline,
    }
}

fn busy() -> ChatError {
    ChatError::Busy { retry_ms: 1_000 }
}

use std::future::Future;
use std::sync::Arc;

use sc_chat::api::wire::RegisterDevice;
use sc_chat::{
    CAP_PUBLIC_CHAT, ChatError, ChatResult, ChatStatus, ConvId, ConversationPage,
    ConversationSummary, CreateConversation, Device, DeviceId, HistoryPage, HistoryQuery,
    LinkClaimed, LinkCreated, LinkMode, LinkPoll, ListQuery, LoginBegin, LoginPoll, LoginTarget,
    Message, PublicOpened, ReportInput, SendInput, Seq, ThreadSnapshot, Transport,
};
use sc_chat_runtime::{Parts, PlainVault, Runtime as ChatRuntime, SystemClock};
use tokio::runtime::{Builder, Runtime};
use tokio::sync::watch;

use crate::media::Media;
use crate::platform::{
    ChatKeys, ChatListener, ChatTransport, Feed, Keys, Shown, Wire, relay_status, shown,
};
use crate::seams::Seams;
use crate::setup::ChatSetup;

const THREADS: usize = 2;

#[derive(uniffi::Object)]
pub struct ChatClient {
    pub(crate) rt: Arc<ChatRuntime>,
    pub(crate) media: Arc<Media>,
    shown: Shown,
    session: watch::Sender<Option<String>>,
    foreground: watch::Sender<bool>,
    executor: Option<Runtime>,
}

#[uniffi::export]
impl ChatClient {
    #[uniffi::constructor]
    pub fn new(
        setup: ChatSetup,
        keys: Arc<dyn ChatKeys>,
        transport: Arc<dyn ChatTransport>,
        listener: Arc<dyn ChatListener>,
    ) -> Result<Arc<Self>, ChatError> {
        Self::start(setup, keys, transport, listener, Seams::default())
    }

    #[uniffi::constructor]
    pub fn new_with_star(
        setup: ChatSetup,
        keys: Arc<dyn ChatKeys>,
        transport: Arc<dyn ChatTransport>,
        star: Arc<dyn ChatTransport>,
        listener: Arc<dyn ChatListener>,
    ) -> Result<Arc<Self>, ChatError> {
        let seams = Seams {
            star: Some(star),
            ..Seams::default()
        };
        Self::start(setup, keys, transport, listener, seams)
    }

    pub fn status(&self) -> ChatStatus {
        shown(&self.shown)
    }

    pub fn set_session(&self, session_id: Option<String>) {
        self.session.send_replace(session_id);
    }

    pub fn set_visible(&self, visible: bool) {
        self.foreground.send_replace(visible);
    }

    pub fn set_focus(&self, conversation_id: Option<ConvId>) {
        self.rt.set_focus(conversation_id);
    }

    pub fn network_changed(&self) {
        self.rt.network_changed();
    }

    pub fn retry_keychain(&self) {
        self.rt.retry_keychain();
    }

    pub async fn login_begin(&self, target: LoginTarget) -> Result<LoginBegin, ChatError> {
        self.run(|rt| async move { rt.login_begin(target).await.map_err(garbled) })
            .await
    }

    pub async fn login_poll(&self, login_request_id: String) -> Result<LoginPoll, ChatError> {
        self.run(|rt| async move { rt.login_poll(&login_request_id).await.map_err(garbled) })
            .await
    }

    pub async fn link_create(&self, mode: LinkMode) -> Result<LinkCreated, ChatError> {
        self.run(|rt| async move { rt.link_create(mode).await.map_err(garbled) })
            .await
    }

    pub async fn link_claim(
        &self,
        mode: LinkMode,
        claim_token: String,
    ) -> Result<LinkClaimed, ChatError> {
        self.run(|rt| async move { rt.link_claim(mode, &claim_token).await.map_err(garbled) })
            .await
    }

    pub async fn link_poll(&self, link_request_id: String) -> Result<LinkPoll, ChatError> {
        self.run(|rt| async move { rt.link_poll(&link_request_id).await.map_err(garbled) })
            .await
    }

    pub async fn log_out(&self) -> Result<(), ChatError> {
        self.run(|rt| async move { rt.log_out().await }).await
    }

    pub async fn conversations(&self, query: ListQuery) -> Result<ConversationPage, ChatError> {
        self.run(|rt| async move { rt.conversations(query).await })
            .await
    }

    pub async fn images_before(
        &self,
        conversation_id: ConvId,
        before: Option<Seq>,
        limit: u32,
    ) -> Result<HistoryPage, ChatError> {
        self.run(|rt| async move { rt.images_before(conversation_id, before, limit).await })
            .await
    }

    pub async fn open_public(&self) -> Result<PublicOpened, ChatError> {
        self.run(|rt| async move { rt.open_public().await }).await
    }

    pub async fn open_thread(&self, conversation_id: ConvId) -> Result<ThreadSnapshot, ChatError> {
        self.run(|rt| async move { rt.open(conversation_id).await })
            .await
    }

    pub async fn history(
        &self,
        conversation_id: ConvId,
        query: HistoryQuery,
    ) -> Result<HistoryPage, ChatError> {
        self.run(|rt| async move { rt.history(conversation_id, query).await })
            .await
    }

    pub async fn create_conversation(
        &self,
        input: CreateConversation,
    ) -> Result<ConversationSummary, ChatError> {
        self.run(|rt| async move { rt.create(input).await }).await
    }

    pub async fn send(&self, input: SendInput) -> Result<Message, ChatError> {
        self.run(|rt| async move { rt.send(input).await }).await
    }

    pub async fn mark_read(&self, conversation_id: ConvId, seq: Seq) -> Result<(), ChatError> {
        self.run(|rt| async move { rt.mark_read(conversation_id, seq).await })
            .await
    }

    pub async fn set_ttl(
        &self,
        conversation_id: ConvId,
        ttl_s: Option<u32>,
    ) -> Result<ConversationSummary, ChatError> {
        self.run(|rt| async move { rt.set_ttl(conversation_id, ttl_s).await })
            .await
    }

    pub async fn report(&self, report: ReportInput) -> Result<(), ChatError> {
        self.run(|rt| async move { rt.report(report).await }).await
    }

    pub async fn devices(&self) -> Result<Vec<Device>, ChatError> {
        self.run(|rt| async move { rt.devices().await }).await
    }

    pub async fn confirm_device(&self, device_id: DeviceId) -> Result<(), ChatError> {
        self.run(|rt| async move { rt.confirm_device(device_id).await })
            .await
    }

    pub async fn device_not_me(&self, device_id: DeviceId) -> Result<(), ChatError> {
        self.run(|rt| async move { rt.device_not_me(device_id).await })
            .await
    }

    pub async fn remove_device(&self, device_id: DeviceId) -> Result<(), ChatError> {
        self.run(|rt| async move { rt.remove_device(device_id).await })
            .await
    }
}

impl ChatClient {
    #[cfg(feature = "testing")]
    pub fn with_seams(
        setup: ChatSetup,
        keys: Arc<dyn ChatKeys>,
        transport: Arc<dyn ChatTransport>,
        listener: Arc<dyn ChatListener>,
        seams: Seams,
    ) -> Result<Arc<Self>, ChatError> {
        Self::start(setup, keys, transport, listener, seams)
    }

    fn start(
        setup: ChatSetup,
        keys: Arc<dyn ChatKeys>,
        transport: Arc<dyn ChatTransport>,
        listener: Arc<dyn ChatListener>,
        seams: Seams,
    ) -> Result<Arc<Self>, ChatError> {
        let executor = Builder::new_multi_thread()
            .worker_threads(THREADS)
            .thread_name("sc-chat")
            .enable_time()
            .build()
            .map_err(|_| ChatError::Internal)?;
        let handle = executor.handle().clone();
        let clock = seams.clock.unwrap_or_else(|| Arc::new(SystemClock));
        let (session, session_rx) = watch::channel(None);
        let (foreground, foreground_rx) = watch::channel(false);
        let rt = Arc::new(ChatRuntime::start(Parts {
            runtime: handle.clone(),
            dir: setup.data_dir.into(),
            device: RegisterDevice {
                platform: setup.platform,
                name: setup.device_name,
                app_version: setup.app_version,
                caps: vec![CAP_PUBLIC_CHAT.to_owned()],
            },
            wake: false,
            public_watch: true,
            clock: clock.clone(),
            transport: Arc::new(Wire(transport)),
            star: seams
                .star
                .map(|star| Arc::new(Wire(star)) as Arc<dyn Transport>),
            channel: seams.channel,
            exchange: seams.exchange,
            vault: Arc::new(PlainVault::new(Keys(keys))),
            events: Arc::new(Feed(listener.clone())),
            session: session_rx,
            foreground: foreground_rx,
        }));
        let shown = relay_status(&rt, listener);
        let media = Arc::new(Media::new(rt.clone(), handle, clock));
        Ok(Arc::new(Self {
            rt,
            media,
            shown,
            session,
            foreground,
            executor: Some(executor),
        }))
    }

    pub(crate) async fn run<T, F, Fut>(&self, call: F) -> ChatResult<T>
    where
        F: FnOnce(Arc<ChatRuntime>) -> Fut,
        Fut: Future<Output = ChatResult<T>> + Send + 'static,
        T: Send + 'static,
    {
        self.spawned(call(self.rt.clone())).await
    }

    pub(crate) async fn run_media<T, F, Fut>(&self, call: F) -> ChatResult<T>
    where
        F: FnOnce(Arc<Media>) -> Fut,
        Fut: Future<Output = ChatResult<T>> + Send + 'static,
        T: Send + 'static,
    {
        self.spawned(call(self.media.clone())).await
    }

    async fn spawned<T: Send + 'static>(
        &self,
        work: impl Future<Output = ChatResult<T>> + Send + 'static,
    ) -> ChatResult<T> {
        let Some(executor) = &self.executor else {
            return Err(ChatError::Internal);
        };
        executor
            .spawn(work)
            .await
            .unwrap_or(Err(ChatError::Internal))
    }
}

fn garbled(error: ChatError) -> ChatError {
    match error {
        ChatError::Crypto => ChatError::Offline,
        other => other,
    }
}

impl Drop for ChatClient {
    fn drop(&mut self) {
        if let Some(executor) = self.executor.take() {
            executor.shutdown_background();
        }
    }
}

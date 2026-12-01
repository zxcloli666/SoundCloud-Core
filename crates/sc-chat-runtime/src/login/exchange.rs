use std::future::Future;

use sc_chat::channel::{BUSY_RETRY_MAX_MS, BUSY_RETRY_MS, Channel, InnerAnswer, InnerCall};
use sc_chat::crypto::DeviceKeys;
use sc_chat::login::seal_login;
use sc_chat::sc_chat_wire::proto::Pow;
use sc_chat::{
    ChatError, DeviceId, Tier, Transport, TransportError, TransportRequest, TransportResponse,
};
use std::sync::Arc;

use super::wire;

pub(crate) struct Signer {
    pub(crate) device_id: DeviceId,
    pub(crate) keys: Arc<DeviceKeys>,
}

pub(crate) struct Call {
    pub(crate) inner: InnerCall,
    pub(crate) session: Option<String>,
    pub(crate) timeout_ms: u64,
}

impl Call {
    pub(crate) fn new(inner: InnerCall, session: Option<String>, timeout_ms: u64) -> Self {
        Self {
            inner,
            session,
            timeout_ms,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Miss {
    Tier(ChatError),
    Fatal(ChatError),
}

pub(crate) async fn over_tiers<F, Fut>(
    order: Vec<Tier>,
    mut attempt: F,
) -> Result<(Tier, InnerAnswer), Miss>
where
    F: FnMut(Tier) -> Fut,
    Fut: Future<Output = Result<InnerAnswer, Miss>>,
{
    let mut missed = ChatError::Offline;
    for tier in order {
        match attempt(tier).await {
            Ok(answer) => return Ok((tier, answer)),
            Err(Miss::Fatal(error)) => return Err(Miss::Fatal(error)),
            Err(Miss::Tier(error)) => missed = error,
        }
    }
    Err(Miss::Tier(missed))
}

pub(crate) async fn attempt(
    channel: &Channel,
    transport: &dyn Transport,
    signer: &Signer,
    call: &Call,
    pow: Option<&Pow>,
    tier: Tier,
) -> Result<InnerAnswer, Miss> {
    let answer = round(channel, transport, signer, call, pow, tier).await?;
    let Some(server_now) = wire::server_now(&answer) else {
        return Ok(answer);
    };
    channel.note_server_now(server_now);
    round(channel, transport, signer, call, pow, tier).await
}

async fn round(
    channel: &Channel,
    transport: &dyn Transport,
    signer: &Signer,
    call: &Call,
    pow: Option<&Pow>,
    tier: Tier,
) -> Result<InnerAnswer, Miss> {
    let mut sealed = seal_login(
        channel,
        &signer.keys,
        signer.device_id,
        &call.inner,
        call.session.as_deref(),
        tier,
        pow,
    )
    .map_err(Miss::Fatal)?;
    let request = TransportRequest {
        tier,
        envelope: std::mem::take(&mut sealed.envelope),
        timeout_ms: call.timeout_ms,
        long_poll: false,
    };
    let response = transport.exchange(request).await.map_err(transport_miss)?;
    let body = outer(response)?;
    sealed.open(&body).map_err(Miss::Tier)
}

fn transport_miss(error: TransportError) -> Miss {
    match error {
        TransportError::Cancelled => Miss::Fatal(error.into()),
        _ => Miss::Tier(error.into()),
    }
}

pub(crate) fn outer(response: TransportResponse) -> Result<Vec<u8>, Miss> {
    match response.status {
        200 => Ok(response.body),
        413 => Err(Miss::Fatal(ChatError::Invalid)),
        503 => Err(match response.retry_after_ms {
            Some(retry_ms) => Miss::Fatal(ChatError::Busy {
                retry_ms: retry_ms.clamp(BUSY_RETRY_MS, BUSY_RETRY_MAX_MS),
            }),
            None => Miss::Tier(ChatError::Offline),
        }),
        400 => Err(Miss::Tier(ChatError::Protocol)),
        404 => Err(Miss::Tier(ChatError::Disabled)),
        _ => Err(Miss::Tier(ChatError::Offline)),
    }
}

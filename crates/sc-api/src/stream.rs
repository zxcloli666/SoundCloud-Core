use std::time::Duration;

use bytes::Bytes;
use futures_util::StreamExt;
use futures_util::stream::{self, BoxStream};
use sc_net::{Chunks, NetFailure};

use crate::api::Api;
use crate::call::Call;
use crate::error::ApiError;
use crate::route::Host;
use crate::send::{Answer, Trip};

const STALL: Duration = Duration::from_secs(60);
const ERROR_BODY: usize = 16 * 1024;

pub(crate) struct Live {
    first: Bytes,
    rest: Chunks,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reply {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Reply {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(known, _)| known.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

pub struct Streaming {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: BoxStream<'static, Result<Bytes, ApiError>>,
}

impl Api {
    pub async fn bytes(&self, call: Call) -> Result<Reply, ApiError> {
        let answer = self.send(&call, None).await?;
        Ok(Reply {
            status: answer.status,
            headers: answer.headers,
            body: answer.body,
        })
    }

    pub async fn stream(&self, call: Call) -> Result<Streaming, ApiError> {
        let stall = call.stall.unwrap_or(STALL);
        let answer = self.send(&call, Some(stall)).await?;
        let body = match answer.live {
            Some(live) => stream::once(async { Ok(live.first) })
                .chain(live.rest.map(|chunk| chunk.map_err(net_error)))
                .boxed(),
            None => stream::empty().boxed(),
        };
        Ok(Streaming {
            status: answer.status,
            headers: answer.headers,
            body,
        })
    }

    pub(crate) async fn attempt(
        &self,
        trip: &Trip<'_>,
        host: Host,
        limit: Duration,
    ) -> Result<Answer, NetFailure> {
        let request = self.request(trip, host, limit);
        let Some(stall) = trip.stall else {
            let response = self.0.net.fetch(request).await;
            return match response.head {
                sc_net::Head::Answer {
                    status, headers, ..
                } => Ok(Answer {
                    status,
                    headers,
                    body: response.body,
                    took: Duration::ZERO,
                    live: None,
                }),
                sc_net::Head::Failed { error } => Err(error),
            };
        };
        let mut opened = self.0.net.open(request, stall).await?;
        let mut answer = Answer {
            status: opened.status,
            headers: opened.headers,
            body: Vec::new(),
            took: Duration::ZERO,
            live: None,
        };
        if (200..300).contains(&answer.status) {
            if let Some(first) = opened.body.next().await {
                answer.live = Some(Live {
                    first: first?,
                    rest: opened.body,
                });
            }
            return Ok(answer);
        }
        while answer.body.len() < ERROR_BODY {
            match opened.body.next().await {
                Some(Ok(chunk)) => answer.body.extend_from_slice(&chunk),
                _ => break,
            }
        }
        Ok(answer)
    }
}

fn net_error(failure: NetFailure) -> ApiError {
    ApiError::Net {
        kind: failure.kind,
        message: failure.message,
    }
}

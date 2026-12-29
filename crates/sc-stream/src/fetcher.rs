use bytes::Bytes;
use futures_util::future::BoxFuture;

use crate::error::StreamError;

#[derive(Debug, Clone)]
pub struct FetchedChunk {
    pub data: Bytes,
    pub total_len: Option<u64>,
    pub content_range_start: Option<u64>,
    pub status: u16,
}

impl FetchedChunk {
    pub fn full(data: Bytes) -> Self {
        let len = data.len() as u64;
        Self {
            data,
            total_len: Some(len),
            content_range_start: Some(0),
            status: 200,
        }
    }

    pub fn partial(data: Bytes, start: u64, total_len: Option<u64>) -> Self {
        Self {
            data,
            total_len,
            content_range_start: Some(start),
            status: 206,
        }
    }

    pub fn ensure_success(self, url: &str) -> Result<Self, StreamError> {
        if (200..300).contains(&self.status) {
            Ok(self)
        } else {
            Err(StreamError::Http {
                status: self.status,
                url: url.to_owned(),
            })
        }
    }
}

pub trait SegmentFetcher: Send + Sync + 'static {
    fn fetch(
        &self,
        url: &str,
        range: Option<(u64, Option<u64>)>,
    ) -> BoxFuture<'static, Result<FetchedChunk, StreamError>>;
}

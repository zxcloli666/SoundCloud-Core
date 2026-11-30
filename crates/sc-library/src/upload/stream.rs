use std::time::Duration;

use bytes::Bytes;
use futures_util::Stream;
use tokio::io::AsyncReadExt;
use tokio::time::Instant;

use crate::library::Library;

const CHUNK_BYTES: usize = 256 * 1024;
const EMIT_EVERY: Duration = Duration::from_millis(200);

#[derive(Clone)]
pub(super) struct Reporter {
    pub library: Library,
    pub id: String,
    pub total: u64,
}

impl Reporter {
    pub fn emit(&self, sent: u64) {
        self.library.upload_progress(&self.id, sent, self.total);
    }
}

struct ReadState {
    file: tokio::fs::File,
    reporter: Reporter,
    sent: u64,
    emitted_at: Instant,
}

pub(super) fn file_stream(
    file: tokio::fs::File,
    reporter: Reporter,
) -> impl Stream<Item = std::io::Result<Bytes>> + Send + 'static {
    let state = ReadState {
        file,
        reporter,
        sent: 0,
        emitted_at: Instant::now(),
    };
    futures_util::stream::try_unfold(state, |mut state| async move {
        let mut buffer = vec![0u8; CHUNK_BYTES];
        let read = state.file.read(&mut buffer).await?;
        if read == 0 {
            state.reporter.emit(state.sent);
            return Ok(None);
        }
        buffer.truncate(read);
        state.sent += read as u64;
        if state.emitted_at.elapsed() >= EMIT_EVERY || state.sent >= state.reporter.total {
            state.emitted_at = Instant::now();
            state.reporter.emit(state.sent);
        }
        Ok(Some((Bytes::from(buffer), state)))
    })
}

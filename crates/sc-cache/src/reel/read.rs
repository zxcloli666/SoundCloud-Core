use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::state::AudioReel;
use super::waiters::Waiter;

const READ_POLL: Duration = Duration::from_millis(50);

enum Ready {
    End(u64),
    Eof,
}

struct Waiting<'a> {
    reel: &'a AudioReel,
    reader: u64,
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        let reader = self.reader;
        self.reel
            .state()
            .waiting
            .retain(|waiter| waiter.reader != reader);
    }
}

impl AudioReel {
    pub(crate) fn read_at_file(
        &self,
        offset: u64,
        buf: &mut [u8],
        file: &std::fs::File,
        cancel: &AtomicBool,
    ) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        if cancel.load(Ordering::Acquire) {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
        }
        if let Some(ready) = self.try_ready(offset)? {
            return finish_read(ready, offset, buf, file);
        }
        let reader = self.next_waiter_id();
        let ready = {
            let _waiting = Waiting { reel: self, reader };
            let mut pushed = false;
            let mut guard = self.state();
            loop {
                if cancel.load(Ordering::Acquire) {
                    return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
                }
                if let Some(end) = guard.have.run_end(offset)
                    && end > offset
                {
                    break Ready::End(end);
                }
                if guard.complete || guard.total.is_some_and(|total| offset >= total) {
                    break Ready::Eof;
                }
                if let Some(err) = &guard.failed {
                    return Err(io::Error::other(err.clone()));
                }
                if !pushed {
                    guard.waiting.push(Waiter {
                        reader,
                        at: offset,
                        since: Instant::now(),
                    });
                    pushed = true;
                    self.poke.notify_one();
                }
                let (next_guard, _) = match self.condvar.wait_timeout(guard, READ_POLL) {
                    Ok(pair) => pair,
                    Err(poison) => poison.into_inner(),
                };
                guard = next_guard;
            }
        };
        finish_read(ready, offset, buf, file)
    }

    fn try_ready(&self, offset: u64) -> io::Result<Option<Ready>> {
        let state = self.state();
        if let Some(end) = state.have.run_end(offset)
            && end > offset
        {
            return Ok(Some(Ready::End(end)));
        }
        if state.complete || state.total.is_some_and(|total| offset >= total) {
            return Ok(Some(Ready::Eof));
        }
        if let Some(err) = &state.failed {
            return Err(io::Error::other(err.clone()));
        }
        Ok(None)
    }
}

fn finish_read(
    ready: Ready,
    offset: u64,
    buf: &mut [u8],
    file: &std::fs::File,
) -> io::Result<usize> {
    match ready {
        Ready::End(end) => {
            let want = buf.len().min((end - offset) as usize);
            read_file_at(file, &mut buf[..want], offset)
        }
        Ready::Eof => Ok(0),
    }
}

#[cfg(unix)]
fn read_file_at(file: &std::fs::File, dst: &mut [u8], offset: u64) -> io::Result<usize> {
    use std::os::unix::fs::FileExt;
    file.read_at(dst, offset)
}

#[cfg(windows)]
fn read_file_at(file: &std::fs::File, dst: &mut [u8], offset: u64) -> io::Result<usize> {
    use std::os::windows::fs::FileExt;
    file.seek_read(dst, offset)
}

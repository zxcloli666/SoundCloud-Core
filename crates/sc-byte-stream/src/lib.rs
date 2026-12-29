use std::io;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use tokio::sync::watch;

pub trait ByteStream: Send + Sync + 'static {
    fn total_len(&self) -> Option<u64>;
    fn supports_range(&self) -> bool;
    fn read_at(&self, offset: u64, buf: &mut [u8], cancel: &AtomicBool) -> io::Result<usize>;
    fn expected_duration(&self) -> Option<Duration> {
        None
    }
    fn on_complete(&self) -> Option<watch::Receiver<Option<Result<PathBuf, String>>>> {
        None
    }
}

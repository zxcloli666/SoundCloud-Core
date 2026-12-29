use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex, PoisonError, RwLock, TryLockError};

use sc_dsp::{DspControl, DspPipeline};

const SHARDS: usize = 16;

struct RegisteredDsp {
    pipeline: Arc<Mutex<DspPipeline>>,
    control: DspControl,
}

static NEXT_HANDLE: AtomicU64 = AtomicU64::new(1);
static REGISTRY: LazyLock<[RwLock<HashMap<u64, RegisteredDsp>>; SHARDS]> =
    LazyLock::new(|| std::array::from_fn(|_| RwLock::new(HashMap::new())));

fn shard(handle: u64) -> &'static RwLock<HashMap<u64, RegisteredDsp>> {
    &REGISTRY[(handle as usize) & (SHARDS - 1)]
}

pub(crate) fn register_pipeline(pipeline: Arc<Mutex<DspPipeline>>, control: DspControl) -> u64 {
    let handle = NEXT_HANDLE.fetch_add(1, Ordering::Relaxed);
    shard(handle)
        .write()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(handle, RegisteredDsp { pipeline, control });
    handle
}

pub(crate) fn unregister_pipeline(handle: u64) {
    let removed = shard(handle)
        .write()
        .unwrap_or_else(PoisonError::into_inner)
        .remove(&handle);
    drop(removed);
}

/// # Safety
/// `ptr` must be valid, properly aligned for `f32`, and point to at least `frames * channels`
/// writable contiguous `f32` samples for the duration of the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sc_dsp_process_interleaved_f32(
    handle: u64,
    ptr: *mut f32,
    frames: u32,
    channels: u16,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        if handle == 0 || ptr.is_null() || channels == 0 {
            return -1;
        }
        if !(ptr as usize).is_multiple_of(std::mem::align_of::<f32>()) {
            return -1;
        }
        if frames == 0 {
            return 0;
        }
        let Some(total_u32) = frames.checked_mul(u32::from(channels)) else {
            return -2;
        };
        let total = total_u32 as usize;
        if total > (isize::MAX as usize) / std::mem::size_of::<f32>() {
            return -2;
        }
        let pipeline = match shard(handle).try_read() {
            Ok(map) => match map.get(&handle) {
                Some(entry) => Arc::clone(&entry.pipeline),
                None => return -3,
            },
            Err(TryLockError::WouldBlock) => return -7,
            Err(TryLockError::Poisoned(_)) => return -4,
        };
        let mut pipe = match pipeline.try_lock() {
            Ok(pipe) => pipe,
            Err(TryLockError::WouldBlock) => return -7,
            Err(TryLockError::Poisoned(_)) => return -4,
        };
        if usize::from(channels) != pipe.channels() {
            return -5;
        }
        let slice = unsafe { std::slice::from_raw_parts_mut(ptr, total) };
        pipe.process_interleaved(slice);
        0
    }))
    .unwrap_or(-6)
}

#[unsafe(no_mangle)]
pub extern "C" fn sc_dsp_is_bypassed(handle: u64) -> u8 {
    catch_unwind(AssertUnwindSafe(|| {
        if handle == 0 {
            return 1;
        }
        match shard(handle).try_read() {
            Ok(map) => match map.get(&handle) {
                Some(entry) => u8::from(entry.control.is_effectively_bypassed()),
                None => 1,
            },
            Err(TryLockError::WouldBlock) => 0,
            Err(TryLockError::Poisoned(_)) => 1,
        }
    }))
    .unwrap_or(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsp::MobileDsp;

    #[test]
    fn busy_pipeline_never_blocks_rt_or_ui_reads() {
        let dsp = MobileDsp::new(48_000, 2).unwrap();
        let handle = dsp.raw_handle();
        dsp.set_gain(0.5);

        let _busy = dsp.pipeline().lock().unwrap();
        assert!(!dsp.is_bypassed());
        assert_eq!(sc_dsp_is_bypassed(handle), 0);

        let bins = dsp.spectrum_bins();
        #[cfg(feature = "dsp-analyser")]
        assert_eq!(bins.len(), 64);
        #[cfg(not(feature = "dsp-analyser"))]
        assert!(bins.is_empty());

        let mut samples = [0.25f32; 8];
        let rc = unsafe { sc_dsp_process_interleaved_f32(handle, samples.as_mut_ptr(), 4, 2) };
        assert_eq!(rc, -7);
    }
}

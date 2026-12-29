use std::hint::spin_loop;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering, fence};

use crate::types::{EQ_BANDS, EqParams};

pub(super) struct AtomicEq {
    seq: AtomicU64,
    enabled: AtomicBool,
    gains: [AtomicU64; EQ_BANDS],
    preamp: AtomicU64,
}

impl AtomicEq {
    pub(super) fn new() -> Self {
        Self {
            seq: AtomicU64::new(0),
            enabled: AtomicBool::new(false),
            gains: std::array::from_fn(|_| AtomicU64::new(0.0f64.to_bits())),
            preamp: AtomicU64::new(0.0f64.to_bits()),
        }
    }

    pub(super) fn store(&self, params: EqParams) {
        loop {
            let old = self.seq.load(Ordering::Relaxed);
            if old & 1 != 0 {
                spin_loop();
                continue;
            }
            if self
                .seq
                .compare_exchange_weak(
                    old,
                    old.wrapping_add(1),
                    Ordering::AcqRel,
                    Ordering::Relaxed,
                )
                .is_ok()
            {
                fence(Ordering::Release);
                self.enabled.store(params.enabled, Ordering::Relaxed);
                for (slot, gain) in self.gains.iter().zip(params.gains) {
                    slot.store(gain.to_bits(), Ordering::Relaxed);
                }
                self.preamp
                    .store(params.preamp.to_bits(), Ordering::Relaxed);
                self.seq.store(old.wrapping_add(2), Ordering::Release);
                return;
            }
        }
    }

    #[cfg(feature = "eq")]
    pub(super) fn try_load(&self) -> Option<EqParams> {
        for _ in 0..4 {
            let seq1 = self.seq.load(Ordering::Acquire);
            if seq1 & 1 != 0 {
                spin_loop();
                continue;
            }
            let enabled = self.enabled.load(Ordering::Relaxed);
            let gains =
                std::array::from_fn(|i| f64::from_bits(self.gains[i].load(Ordering::Relaxed)));
            let preamp = f64::from_bits(self.preamp.load(Ordering::Relaxed));
            fence(Ordering::Acquire);
            let seq2 = self.seq.load(Ordering::Relaxed);
            if seq1 == seq2 {
                return Some(EqParams {
                    enabled,
                    gains,
                    preamp,
                });
            }
        }
        None
    }

    #[cfg(feature = "eq")]
    pub(super) fn load(&self) -> EqParams {
        loop {
            if let Some(params) = self.try_load() {
                return params;
            }
            spin_loop();
        }
    }

    #[cfg(feature = "eq")]
    pub(super) fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }
}

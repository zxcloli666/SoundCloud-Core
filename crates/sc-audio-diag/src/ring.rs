use std::hint::spin_loop;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering, fence};
use std::time::Instant;

use serde::{Deserialize, Serialize};

pub const DEFAULT_RING_CAPACITY: usize = 256;
const MAX_CLAIM_SPINS: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TraceKind {
    LoadStart,
    LoadDone,
    FormatDetected,
    GainResolved,
    SeekStart,
    SeekDone,
    BypassChanged,
    EqUpdated,
    FxUpdated,
    PitchUpdated,
    SpeedUpdated,
    XRun,
    Stall,
    DeviceLost,
    DeviceRestored,
    CrossfadeStart,
    HlsSegment,
    Rebuffer,
    CencError,
    DecodeError,
}

impl TraceKind {
    fn as_u8(self) -> u8 {
        match self {
            Self::LoadStart => 1,
            Self::LoadDone => 2,
            Self::FormatDetected => 3,
            Self::GainResolved => 4,
            Self::SeekStart => 5,
            Self::SeekDone => 6,
            Self::BypassChanged => 7,
            Self::EqUpdated => 8,
            Self::FxUpdated => 9,
            Self::PitchUpdated => 10,
            Self::SpeedUpdated => 11,
            Self::XRun => 12,
            Self::Stall => 13,
            Self::DeviceLost => 14,
            Self::DeviceRestored => 15,
            Self::CrossfadeStart => 16,
            Self::HlsSegment => 17,
            Self::Rebuffer => 18,
            Self::CencError => 19,
            Self::DecodeError => 20,
        }
    }

    fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            1 => Some(Self::LoadStart),
            2 => Some(Self::LoadDone),
            3 => Some(Self::FormatDetected),
            4 => Some(Self::GainResolved),
            5 => Some(Self::SeekStart),
            6 => Some(Self::SeekDone),
            7 => Some(Self::BypassChanged),
            8 => Some(Self::EqUpdated),
            9 => Some(Self::FxUpdated),
            10 => Some(Self::PitchUpdated),
            11 => Some(Self::SpeedUpdated),
            12 => Some(Self::XRun),
            13 => Some(Self::Stall),
            14 => Some(Self::DeviceLost),
            15 => Some(Self::DeviceRestored),
            16 => Some(Self::CrossfadeStart),
            17 => Some(Self::HlsSegment),
            18 => Some(Self::Rebuffer),
            19 => Some(Self::CencError),
            20 => Some(Self::DecodeError),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct TraceEntry {
    pub seq: u64,
    pub at_ms: u64,
    pub kind: TraceKind,
    pub a: u64,
    pub b: u64,
}

struct Slot {
    seq: AtomicU64,
    at_ms: AtomicU64,
    kind: AtomicU8,
    a: AtomicU64,
    b: AtomicU64,
}

impl Slot {
    fn empty() -> Self {
        Self {
            seq: AtomicU64::new(0),
            at_ms: AtomicU64::new(0),
            kind: AtomicU8::new(0),
            a: AtomicU64::new(0),
            b: AtomicU64::new(0),
        }
    }
}

pub struct AudioTraceRing {
    origin: Instant,
    next_seq: AtomicU64,
    slots: Vec<Slot>,
}

impl Default for AudioTraceRing {
    fn default() -> Self {
        Self::new(DEFAULT_RING_CAPACITY)
    }
}

impl AudioTraceRing {
    pub fn new(capacity: usize) -> Self {
        let cap = capacity.max(8);
        let slots = (0..cap).map(|_| Slot::empty()).collect();
        Self {
            origin: Instant::now(),
            next_seq: AtomicU64::new(0),
            slots,
        }
    }

    pub fn push(&self, kind: TraceKind, a: u64, b: u64) {
        let seq = self.next_seq.fetch_add(1, Ordering::Relaxed) + 1;
        let idx = ((seq - 1) as usize) % self.slots.len();
        let slot = &self.slots[idx];
        let at_ms = self.origin.elapsed().as_millis() as u64;

        let mut claimed = false;
        for _ in 0..MAX_CLAIM_SPINS {
            let old = slot.seq.load(Ordering::Relaxed);
            if old & 1 != 0 {
                spin_loop();
                continue;
            }
            if slot
                .seq
                .compare_exchange_weak(old, old | 1, Ordering::AcqRel, Ordering::Relaxed)
                .is_ok()
            {
                claimed = true;
                break;
            }
            spin_loop();
        }
        if !claimed {
            return;
        }

        fence(Ordering::Release);
        slot.at_ms.store(at_ms, Ordering::Relaxed);
        slot.kind.store(kind.as_u8(), Ordering::Relaxed);
        slot.a.store(a, Ordering::Relaxed);
        slot.b.store(b, Ordering::Relaxed);
        slot.seq.store(seq.wrapping_mul(2), Ordering::Release);
    }

    pub fn dump(&self) -> Vec<TraceEntry> {
        let mut out = Vec::with_capacity(self.slots.len());
        for slot in &self.slots {
            let seq1 = slot.seq.load(Ordering::Acquire);
            if seq1 == 0 || seq1 & 1 != 0 {
                continue;
            }
            let at_ms = slot.at_ms.load(Ordering::Relaxed);
            let kind = slot.kind.load(Ordering::Relaxed);
            let a = slot.a.load(Ordering::Relaxed);
            let b = slot.b.load(Ordering::Relaxed);
            fence(Ordering::Acquire);
            let seq2 = slot.seq.load(Ordering::Relaxed);
            if seq1 == seq2
                && let Some(kind) = TraceKind::from_u8(kind)
            {
                out.push(TraceEntry {
                    seq: seq1 / 2,
                    at_ms,
                    kind,
                    a,
                    b,
                });
            }
        }
        out.sort_unstable_by_key(|entry| entry.seq);
        out
    }

    pub fn clear(&self) {
        for slot in &self.slots {
            for _ in 0..MAX_CLAIM_SPINS {
                let old = slot.seq.load(Ordering::Relaxed);
                if old == 0 {
                    break;
                }
                if old & 1 != 0 {
                    spin_loop();
                    continue;
                }
                if slot
                    .seq
                    .compare_exchange_weak(old, 0, Ordering::AcqRel, Ordering::Relaxed)
                    .is_ok()
                {
                    break;
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "ring_tests.rs"]
mod tests;

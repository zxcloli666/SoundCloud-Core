use std::sync::atomic::{
    AtomicBool, AtomicI32, AtomicU8, AtomicU16, AtomicU32, AtomicU64, Ordering,
};

use crate::snapshot::{AudioSnapshot, CodecKind, StageMask};

const FLOOR_DB: f32 = -120.0;

#[derive(Debug, Default)]
pub struct AudioStats {
    codec: AtomicU8,
    src_sample_rate: AtomicU32,
    src_channels: AtomicU16,
    out_sample_rate: AtomicU32,
    out_channels: AtomicU16,
    active_stages: AtomicU32,
    bypassed: AtomicBool,
    callbacks_total: AtomicU64,
    frames_processed: AtomicU64,
    xruns_total: AtomicU64,
    cb_us_last: AtomicU64,
    cb_us_max: AtomicU64,
    cb_budget_us: AtomicU64,
    peak_l_milli_db: AtomicI32,
    peak_r_milli_db: AtomicI32,
    limiter_gr_milli_db: AtomicI32,
    clip_samples: AtomicU64,
    clock_drift_us: AtomicI32,
    load_ms: AtomicU64,
    ttfa_ms: AtomicU64,
    last_seek_ms: AtomicU64,
    seeks_total: AtomicU64,
    decode_errors: AtomicU64,
    rebuffer_count: AtomicU64,
    cenc_segments_ok: AtomicU64,
    cenc_segments_err: AtomicU64,
}

impl AudioStats {
    pub fn new() -> Self {
        let stats = Self::default();
        stats
            .peak_l_milli_db
            .store(db_to_milli(FLOOR_DB), Ordering::Relaxed);
        stats
            .peak_r_milli_db
            .store(db_to_milli(FLOOR_DB), Ordering::Relaxed);
        stats
    }

    pub fn set_source_format(&self, codec: CodecKind, sample_rate: u32, channels: u16) {
        self.codec.store(codec.as_u8(), Ordering::Relaxed);
        self.src_sample_rate.store(sample_rate, Ordering::Relaxed);
        self.src_channels.store(channels, Ordering::Relaxed);
    }

    pub fn set_output_format(&self, sample_rate: u32, channels: u16, budget_us: u64) {
        self.out_sample_rate.store(sample_rate, Ordering::Relaxed);
        self.out_channels.store(channels, Ordering::Relaxed);
        self.cb_budget_us.store(budget_us, Ordering::Relaxed);
    }

    pub fn set_stages(&self, mask: StageMask, bypassed: bool) {
        self.active_stages.store(mask.0, Ordering::Relaxed);
        self.bypassed.store(bypassed, Ordering::Relaxed);
    }

    pub fn record_callback(
        &self,
        frames: u64,
        elapsed_us: u64,
        peak_l: f32,
        peak_r: f32,
        limiter_gr_db: f32,
        clips: u64,
    ) {
        self.callbacks_total.fetch_add(1, Ordering::Relaxed);
        self.frames_processed.fetch_add(frames, Ordering::Relaxed);
        self.cb_us_last.store(elapsed_us, Ordering::Relaxed);
        self.cb_us_max.fetch_max(elapsed_us, Ordering::Relaxed);
        self.peak_l_milli_db
            .store(db_to_milli(linear_to_db(peak_l)), Ordering::Relaxed);
        self.peak_r_milli_db
            .store(db_to_milli(linear_to_db(peak_r)), Ordering::Relaxed);
        self.limiter_gr_milli_db
            .store(db_to_milli(limiter_gr_db), Ordering::Relaxed);
        if clips > 0 {
            self.clip_samples.fetch_add(clips, Ordering::Relaxed);
        }
    }

    pub fn record_xrun(&self) {
        self.xruns_total.fetch_add(1, Ordering::Relaxed);
    }

    pub fn set_clock_drift_ms(&self, drift_ms: f32) {
        let clamped = (drift_ms * 1000.0).clamp(i32::MIN as f32, i32::MAX as f32) as i32;
        self.clock_drift_us.store(clamped, Ordering::Relaxed);
    }

    pub fn set_load_ms(&self, ms: u64) {
        self.load_ms.store(ms, Ordering::Relaxed);
    }

    pub fn set_ttfa_ms(&self, ms: u64) {
        self.ttfa_ms.store(ms, Ordering::Relaxed);
    }

    pub fn record_seek_ms(&self, ms: u64) {
        self.last_seek_ms.store(ms, Ordering::Relaxed);
        self.seeks_total.fetch_add(1, Ordering::Relaxed);
    }

    pub fn record_decode_error(&self) {
        self.decode_errors.fetch_add(1, Ordering::Relaxed);
    }

    pub fn record_rebuffer(&self) {
        self.rebuffer_count.fetch_add(1, Ordering::Relaxed);
    }

    pub fn record_cenc_ok(&self) {
        self.cenc_segments_ok.fetch_add(1, Ordering::Relaxed);
    }

    pub fn record_cenc_err(&self) {
        self.cenc_segments_err.fetch_add(1, Ordering::Relaxed);
    }

    pub fn reset_peaks_and_max(&self) {
        self.cb_us_max.store(0, Ordering::Relaxed);
        self.peak_l_milli_db
            .store(db_to_milli(FLOOR_DB), Ordering::Relaxed);
        self.peak_r_milli_db
            .store(db_to_milli(FLOOR_DB), Ordering::Relaxed);
        self.limiter_gr_milli_db.store(0, Ordering::Relaxed);
    }

    pub fn snapshot(&self) -> AudioSnapshot {
        let mask = StageMask(self.active_stages.load(Ordering::Relaxed));
        AudioSnapshot {
            codec: CodecKind::from_u8(self.codec.load(Ordering::Relaxed)),
            src_sample_rate: self.src_sample_rate.load(Ordering::Relaxed),
            src_channels: self.src_channels.load(Ordering::Relaxed),
            out_sample_rate: self.out_sample_rate.load(Ordering::Relaxed),
            out_channels: self.out_channels.load(Ordering::Relaxed),
            active_stages_mask: mask.0,
            active_stages: mask.names().into_iter().map(str::to_owned).collect(),
            bypassed: self.bypassed.load(Ordering::Relaxed),
            callbacks_total: self.callbacks_total.load(Ordering::Relaxed),
            frames_processed: self.frames_processed.load(Ordering::Relaxed),
            xruns_total: self.xruns_total.load(Ordering::Relaxed),
            cb_us_last: self.cb_us_last.load(Ordering::Relaxed),
            cb_us_max: self.cb_us_max.load(Ordering::Relaxed),
            cb_budget_us: self.cb_budget_us.load(Ordering::Relaxed),
            peak_l_db: milli_to_db(self.peak_l_milli_db.load(Ordering::Relaxed)),
            peak_r_db: milli_to_db(self.peak_r_milli_db.load(Ordering::Relaxed)),
            limiter_gr_db: milli_to_db(self.limiter_gr_milli_db.load(Ordering::Relaxed)),
            clip_samples: self.clip_samples.load(Ordering::Relaxed),
            clock_drift_ms: self.clock_drift_us.load(Ordering::Relaxed) as f32 / 1000.0,
            load_ms: self.load_ms.load(Ordering::Relaxed),
            ttfa_ms: self.ttfa_ms.load(Ordering::Relaxed),
            last_seek_ms: self.last_seek_ms.load(Ordering::Relaxed),
            seeks_total: self.seeks_total.load(Ordering::Relaxed),
            decode_errors: self.decode_errors.load(Ordering::Relaxed),
            rebuffer_count: self.rebuffer_count.load(Ordering::Relaxed),
            cenc_segments_ok: self.cenc_segments_ok.load(Ordering::Relaxed),
            cenc_segments_err: self.cenc_segments_err.load(Ordering::Relaxed),
        }
    }
}

fn linear_to_db(peak: f32) -> f32 {
    if peak <= 1e-6 || !peak.is_finite() {
        FLOOR_DB
    } else {
        (20.0 * peak.log10()).max(FLOOR_DB)
    }
}

fn db_to_milli(db: f32) -> i32 {
    (db.clamp(-200.0, 200.0) * 1000.0).round() as i32
}

fn milli_to_db(milli: i32) -> f32 {
    milli as f32 / 1000.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_and_snapshots_atomic_metrics() {
        let stats = AudioStats::new();
        stats.set_source_format(CodecKind::Aac, 44_100, 2);
        stats.set_output_format(48_000, 2, 21_333);
        stats.set_stages(StageMask(StageMask::EQ | StageMask::LIMITER), false);
        stats.record_callback(1024, 420, 0.5, 0.25, -1.5, 2);
        stats.record_callback(1024, 300, 0.5, 0.25, -0.5, 0);
        stats.record_xrun();
        stats.record_seek_ms(14);
        stats.record_cenc_ok();
        stats.set_ttfa_ms(120);

        let snap = stats.snapshot();
        assert_eq!(snap.codec, CodecKind::Aac);
        assert_eq!(snap.src_sample_rate, 44_100);
        assert_eq!(snap.out_sample_rate, 48_000);
        assert_eq!(snap.active_stages, vec!["eq", "limiter"]);
        assert!(!snap.bypassed);
        assert_eq!(snap.callbacks_total, 2);
        assert_eq!(snap.frames_processed, 2048);
        assert_eq!(snap.cb_us_last, 300);
        assert_eq!(snap.cb_us_max, 420);
        assert_eq!(snap.xruns_total, 1);
        assert_eq!(snap.clip_samples, 2);
        assert!((snap.peak_l_db - (-6.02)).abs() < 0.05);
        assert!((snap.limiter_gr_db - (-0.5)).abs() < 0.01);
        assert_eq!(snap.ttfa_ms, 120);
        assert_eq!(snap.last_seek_ms, 14);
        assert_eq!(snap.seeks_total, 1);
        assert_eq!(snap.cenc_segments_ok, 1);
    }
}

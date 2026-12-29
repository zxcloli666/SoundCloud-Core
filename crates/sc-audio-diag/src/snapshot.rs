use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CodecKind {
    #[default]
    Unknown,
    Mp3,
    Aac,
    Mp4,
    Opus,
    Flac,
    Vorbis,
    Wav,
    Pcm,
}

impl CodecKind {
    pub fn from_u8(raw: u8) -> Self {
        match raw {
            1 => Self::Mp3,
            2 => Self::Aac,
            3 => Self::Mp4,
            4 => Self::Opus,
            5 => Self::Flac,
            6 => Self::Vorbis,
            7 => Self::Wav,
            8 => Self::Pcm,
            _ => Self::Unknown,
        }
    }

    pub fn as_u8(self) -> u8 {
        match self {
            Self::Unknown => 0,
            Self::Mp3 => 1,
            Self::Aac => 2,
            Self::Mp4 => 3,
            Self::Opus => 4,
            Self::Flac => 5,
            Self::Vorbis => 6,
            Self::Wav => 7,
            Self::Pcm => 8,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct StageMask(pub u32);

impl StageMask {
    pub const NONE: Self = Self(0);
    pub const GAIN: u32 = 1 << 0;
    pub const PITCH: u32 = 1 << 1;
    pub const RESAMPLE: u32 = 1 << 2;
    pub const EQ: u32 = 1 << 3;
    pub const REVERB: u32 = 1 << 4;
    pub const PAN_8D: u32 = 1 << 5;
    pub const BASS: u32 = 1 << 6;
    pub const LIMITER: u32 = 1 << 7;
    pub const ANALYSER: u32 = 1 << 8;

    pub fn has(self, bit: u32) -> bool {
        self.0 & bit != 0
    }

    pub fn names(self) -> Vec<&'static str> {
        const LABELS: [(u32, &str); 9] = [
            (StageMask::GAIN, "gain"),
            (StageMask::PITCH, "pitch"),
            (StageMask::RESAMPLE, "resample"),
            (StageMask::EQ, "eq"),
            (StageMask::REVERB, "reverb"),
            (StageMask::PAN_8D, "8d"),
            (StageMask::BASS, "bass"),
            (StageMask::LIMITER, "limiter"),
            (StageMask::ANALYSER, "analyser"),
        ];
        LABELS
            .iter()
            .filter_map(|&(bit, name)| self.has(bit).then_some(name))
            .collect()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct AudioSnapshot {
    pub codec: CodecKind,
    pub src_sample_rate: u32,
    pub src_channels: u16,
    pub out_sample_rate: u32,
    pub out_channels: u16,
    pub active_stages_mask: u32,
    pub active_stages: Vec<String>,
    pub bypassed: bool,
    pub callbacks_total: u64,
    pub frames_processed: u64,
    pub xruns_total: u64,
    pub cb_us_last: u64,
    pub cb_us_max: u64,
    pub cb_budget_us: u64,
    pub peak_l_db: f32,
    pub peak_r_db: f32,
    pub limiter_gr_db: f32,
    pub clip_samples: u64,
    pub clock_drift_ms: f32,
    pub load_ms: u64,
    pub ttfa_ms: u64,
    pub last_seek_ms: u64,
    pub seeks_total: u64,
    pub decode_errors: u64,
    pub rebuffer_count: u64,
    pub cenc_segments_ok: u64,
    pub cenc_segments_err: u64,
}

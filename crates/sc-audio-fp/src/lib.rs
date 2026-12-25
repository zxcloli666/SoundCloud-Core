mod accumulator;
pub mod level;
pub mod local;
pub mod resample;
pub mod shazam;

pub use accumulator::{CaptureAccumulator, CaptureProbe, DEFAULT_MAX_SECONDS};
pub use level::{LEVEL_BANDS, LEVEL_FRAME_BYTES, LevelFrame, LevelMeter};
pub use local::{
    LOCAL_FP_VERSION, LocalFingerprint, LocalFpError, LocalFpHash, LocalFpMode, MAX_INDEX_HASHES,
    MAX_QUERY_HASHES, decode_local_fp, encode_local_fp, extract_local_fp, match_local_fp,
};
pub use resample::{Resampler, TARGET_SAMPLE_RATE, downmix_f32, downmix_i16, resample_mono};
pub use shazam::{
    FrequencyBand, FrequencyPeak, SHAZAM_URI_PREFIX, ShazamError, ShazamGenerator, ShazamSignature,
    decode_shazam_binary, decode_shazam_uri, encode_shazam_binary, encode_shazam_uri,
};

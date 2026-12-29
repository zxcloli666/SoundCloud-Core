mod common;

#[cfg(all(feature = "sound", feature = "dsp-fx", feature = "diag"))]
use std::fs;
use std::sync::Arc;

use common::VecLogSink;
#[cfg(all(feature = "sound", feature = "dsp-fx", feature = "diag"))]
use common::{stereo_sine, unique_tmp_path};
use sc_mobile_ffi::{MobileDsp, MobileLogLevel, init_mobile_logging, set_mobile_log_level};
#[cfg(all(feature = "sound", feature = "dsp-fx", feature = "diag"))]
use sc_mobile_ffi::{
    MobileSound, mobile_ffi_features, sc_dsp_is_bypassed, sc_dsp_process_interleaved_f32,
};

#[test]
fn logging_captures_dsp_events_and_respects_level() {
    let sink = Arc::new(VecLogSink::new());
    init_mobile_logging(MobileLogLevel::Info, sink.clone());

    let _dsp = MobileDsp::new(48_000, 2).unwrap();
    let entries = sink.snapshot();
    assert!(
        entries
            .iter()
            .any(|(lvl, target, msg)| *lvl == MobileLogLevel::Info
                && target == "sc_mobile_ffi::dsp"
                && msg.contains("mobile dsp initialized")
                && msg.contains("sample_rate=48000")),
        "expected dsp init log, got {entries:?}"
    );

    set_mobile_log_level(MobileLogLevel::Off);
    let _dsp2 = MobileDsp::new(44_100, 2).unwrap();
    assert!(
        !sink
            .snapshot()
            .iter()
            .any(|(_, _, msg)| msg.contains("sample_rate=44100")),
        "log should be suppressed when level is Off"
    );

    set_mobile_log_level(MobileLogLevel::Info);
    let _dsp3 = MobileDsp::new(32_000, 2).unwrap();
    assert!(
        sink.snapshot()
            .iter()
            .any(|(_, _, msg)| msg.contains("sample_rate=32000")),
        "log should resume after raising level back to Info"
    );
}

#[cfg(all(feature = "sound", feature = "dsp-fx", feature = "diag"))]
#[test]
fn sound_to_dsp_zero_copy_c_abi_and_diag_flow() {
    let dsp = MobileDsp::new(48_000, 2).unwrap();
    let handle = dsp.raw_handle();
    assert_ne!(handle, 0);
    assert!(dsp.is_bypassed());
    assert_eq!(sc_dsp_is_bypassed(handle), 1);

    let sound = MobileSound::new(None).unwrap();
    let catalog = sound.catalog_json().unwrap();
    assert!(catalog.contains("slowed_reverb"));

    let original = stereo_sine(1024, 48_000.0, 440.0, 0.35);
    let mut bypassed_buf = original.clone();
    let rc = unsafe { sc_dsp_process_interleaved_f32(handle, bypassed_buf.as_mut_ptr(), 1024, 2) };
    assert_eq!(rc, 0);
    assert_eq!(bypassed_buf, original);

    let snap = sound.set_premium(true);
    assert!(!snap.eq_enabled);
    assert!(!snap.fx_active);

    let snap = sound.set_track(Some("sc:tracks:42".into()));
    assert!(!snap.track_saved);
    let snap = sound.set_eq_band(2, 6.0).unwrap();
    assert!(snap.eq_enabled);
    let snap = sound.select_effect("bass".into()).unwrap();
    assert!(snap.fx_active);
    let snap = sound.remember_track().unwrap();
    assert!(snap.track_saved);

    let applied = sound.apply_to_dsp(&dsp);
    assert!(applied.eq_enabled);
    assert!(applied.fx_active);
    assert!(!dsp.is_bypassed());
    assert_eq!(sc_dsp_is_bypassed(handle), 0);

    let pre_wav = unique_tmp_path("pre.wav");
    let post_wav = unique_tmp_path("post.wav");
    dsp.start_pre_wav_tap(pre_wav.to_string_lossy().into_owned(), 1.0)
        .unwrap();
    dsp.start_post_wav_tap(post_wav.to_string_lossy().into_owned(), 1.0)
        .unwrap();

    let mut active_buf = stereo_sine(2048, 48_000.0, 125.0, 0.4);
    let before_active = active_buf.clone();
    let rc = unsafe { sc_dsp_process_interleaved_f32(handle, active_buf.as_mut_ptr(), 2048, 2) };
    assert_eq!(rc, 0);
    assert_ne!(active_buf, before_active);
    let peak = active_buf.iter().fold(0.0f32, |m, &s| m.max(s.abs()));
    assert!(peak <= 1.02, "peak exceeded limiter ceiling: {peak}");

    dsp.stop_wav_taps().unwrap();
    assert_eq!(&fs::read(&pre_wav).unwrap()[0..4], b"RIFF");
    assert_eq!(&fs::read(&post_wav).unwrap()[0..4], b"RIFF");
    let _ = fs::remove_file(&pre_wav);
    let _ = fs::remove_file(&post_wav);

    let diag_json = dsp.debug_snapshot_json().unwrap();
    let diag: serde_json::Value = serde_json::from_str(&diag_json).unwrap();
    assert_eq!(diag["bypassed"], false);
    assert_eq!(diag["frames_processed"], 1024 + 2048);

    let trace_json = dsp.dump_trace_json().unwrap();
    let trace: serde_json::Value = serde_json::from_str(&trace_json).unwrap();
    assert!(trace.as_array().unwrap().len() >= 2);

    let state_json = sound.export_state_json().unwrap();
    let restored = MobileSound::new(Some(state_json)).unwrap();
    let restored_snap = restored.set_track(Some("sc:tracks:42".into()));
    assert!(restored_snap.track_saved);
    assert!(restored_snap.eq_enabled);

    assert_eq!(
        unsafe { sc_dsp_process_interleaved_f32(handle, std::ptr::null_mut(), 16, 2) },
        -1
    );
    assert_eq!(
        unsafe { sc_dsp_process_interleaved_f32(handle, active_buf.as_mut_ptr(), 16, 1) },
        -5
    );
    assert_eq!(
        unsafe { sc_dsp_process_interleaved_f32(handle, active_buf.as_mut_ptr(), u32::MAX, 2) },
        -2
    );

    drop(dsp);
    assert_eq!(
        unsafe { sc_dsp_process_interleaved_f32(handle, active_buf.as_mut_ptr(), 16, 2) },
        -3
    );
    assert_eq!(sc_dsp_is_bypassed(handle), 1);
    assert!(mobile_ffi_features().contains(&"sound".to_owned()));
}

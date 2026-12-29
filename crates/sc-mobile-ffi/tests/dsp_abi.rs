mod common;

use sc_mobile_ffi::{MobileDsp, sc_dsp_is_bypassed, sc_dsp_process_interleaved_f32};

#[test]
fn c_abi_validates_null_alignment_overflow_and_channels() {
    let dsp = MobileDsp::new(48_000, 2).unwrap();
    let handle = dsp.raw_handle();
    assert_eq!(sc_dsp_is_bypassed(handle), 1);

    let mut samples = [0.0f32; 16];
    let unaligned = unsafe { (samples.as_mut_ptr() as *mut u8).add(1) as *mut f32 };

    assert_eq!(
        unsafe { sc_dsp_process_interleaved_f32(0, samples.as_mut_ptr(), 4, 2) },
        -1
    );
    assert_eq!(
        unsafe { sc_dsp_process_interleaved_f32(handle, std::ptr::null_mut(), 4, 2) },
        -1
    );
    assert_eq!(
        unsafe { sc_dsp_process_interleaved_f32(handle, samples.as_mut_ptr(), 4, 0) },
        -1
    );
    assert_eq!(
        unsafe { sc_dsp_process_interleaved_f32(handle, unaligned, 4, 2) },
        -1
    );
    assert_eq!(
        unsafe { sc_dsp_process_interleaved_f32(handle, samples.as_mut_ptr(), 0, 2) },
        0
    );
    assert_eq!(
        unsafe { sc_dsp_process_interleaved_f32(handle, samples.as_mut_ptr(), u32::MAX, 2) },
        -2
    );
    assert_eq!(
        unsafe { sc_dsp_process_interleaved_f32(handle, samples.as_mut_ptr(), 4, 1) },
        -5
    );

    drop(dsp);
    assert_eq!(
        unsafe { sc_dsp_process_interleaved_f32(handle, samples.as_mut_ptr(), 4, 2) },
        -3
    );
    assert_eq!(sc_dsp_is_bypassed(handle), 1);
}

#[cfg(feature = "dsp-analyser")]
#[test]
fn spectrum_bins_update_and_read_lock_free() {
    let dsp = MobileDsp::new(48_000, 2).unwrap();
    let handle = dsp.raw_handle();
    dsp.set_analyser_enabled(true);
    assert!(!dsp.is_bypassed());
    assert_eq!(sc_dsp_is_bypassed(handle), 0);

    let mut sine = common::stereo_sine(4096, 48_000.0, 1000.0, 0.5);
    let rc = unsafe { sc_dsp_process_interleaved_f32(handle, sine.as_mut_ptr(), 4096, 2) };
    assert_eq!(rc, 0);

    let bins = dsp.spectrum_bins();
    assert_eq!(bins.len(), 64);
    assert!(
        bins.iter().any(|&v| v > 0.05),
        "expected non-zero spectrum bins, got {bins:?}"
    );

    dsp.set_analyser_enabled(false);
    let cleared = dsp.spectrum_bins();
    assert!(cleared.iter().all(|&v| v == 0.0));
}

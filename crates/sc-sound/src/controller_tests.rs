use crate::controller::{SoundController, SoundError, SoundState};
use crate::fx::EffectPreset;
use crate::transfer::EqFileFormat;

#[test]
fn controller_handles_eq_presets_effects_and_per_track_without_store() {
    let mut ctrl = SoundController::default();
    assert_eq!(
        ctrl.select_effect(EffectPreset::SlowedReverb),
        Err(SoundError::PremiumRequired)
    );

    ctrl.set_premium(true);
    let out = ctrl.apply_eq_preset("bassBoost").unwrap();
    assert!(out.eq.enabled);
    assert!(out.eq_params.enabled);
    assert_eq!(out.eq.gains[0], 6.0);

    let out = ctrl.set_track(Some("soundcloud:tracks:1".to_owned()));
    assert!(!out.track_saved);
    let out = ctrl.remember_track().unwrap();
    assert!(out.track_saved);

    let out = ctrl.select_effect(EffectPreset::SlowedReverb).unwrap();
    assert_eq!(out.speed_change.map(|s| s.rate), Some(0.85));
    assert!(out.fx_settings.reverb > 0.4);

    let out = ctrl.set_track(Some("soundcloud:tracks:2".to_owned()));
    assert!(!out.track_saved);
    assert_eq!(out.speed_change.map(|s| s.rate), Some(1.0));
    assert_eq!(out.fx_settings.reverb, 0.0);

    let json = serde_json::to_string(ctrl.state()).unwrap();
    let restored: SoundState = serde_json::from_str(&json).unwrap();
    let mut ctrl2 = SoundController::new(restored);
    ctrl2.set_premium(true);
    let back = ctrl2.set_track(Some("soundcloud:tracks:1".to_owned()));
    assert!(back.track_saved);
    assert!(back.fx_settings.reverb > 0.4);

    let exported = ctrl2.export_eq(EqFileFormat::Apo);
    let (imported, _) = ctrl2.import_eq(&exported).unwrap();
    assert!(imported.used >= 10);
}

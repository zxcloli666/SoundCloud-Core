use sc_player::PitchMode;

use crate::fx::{EffectPreset, Fx, FxPatch};
use crate::speed::Speed;

fn live(rate: f64, pitch: f64, pitch_mode: PitchMode) -> Speed {
    Speed {
        rate,
        pitch,
        pitch_mode,
    }
}

#[test]
fn a_preset_with_a_rate_remembers_the_speed_it_replaced() {
    let before = live(1.1, 3.0, PitchMode::Manual);
    let (fx, speed) = Fx::default().select(EffectPreset::SlowedReverb, before);
    assert!(fx.enabled);
    assert_eq!(fx.preset, EffectPreset::SlowedReverb);
    assert_eq!(fx.restore, Some(before));
    assert_eq!(
        (fx.reverb, fx.room, fx.eight_d, fx.bass_db),
        (0.45, 0.75, false, 0.0)
    );
    assert_eq!(speed, Some(live(0.85, 3.0, PitchMode::Auto)));
}

#[test]
fn switching_presets_keeps_the_first_restore_point() {
    let before = live(1.0, 0.0, PitchMode::Auto);
    let (slowed, _) = Fx::default().select(EffectPreset::SlowedReverb, before);
    let (sped, speed) = slowed.select(EffectPreset::SpedUp, live(0.85, 0.0, PitchMode::Auto));
    assert_eq!(sped.restore, Some(before));
    assert_eq!(speed.map(|speed| speed.rate), Some(1.25));
    assert_eq!(sped.reverb, 0.0);
    assert_eq!(sped.room, 0.75);
}

#[test]
fn a_preset_without_a_rate_goes_back_to_the_saved_speed() {
    let before = live(1.2, -1.0, PitchMode::Manual);
    let (slowed, _) = Fx::default().select(EffectPreset::SlowedReverb, before);
    let (bass, speed) = slowed.select(EffectPreset::Bass, live(0.85, 0.0, PitchMode::Auto));
    assert_eq!(speed, Some(before));
    assert_eq!(bass.bass_db, 8.0);
    let (eight, _) = bass.select(EffectPreset::EightD, before);
    assert!(eight.eight_d);
    assert_eq!(eight.eight_d_hz, 0.15);
    assert_eq!(eight.bass_db, 0.0);
}

#[test]
fn off_restores_the_speed_and_forgets_it() {
    let before = live(1.3, 0.0, PitchMode::Auto);
    let (slowed, _) = Fx::default().select(EffectPreset::SlowedReverb, before);
    let (off, speed) = slowed.select(EffectPreset::Off, live(0.85, 0.0, PitchMode::Auto));
    assert_eq!(speed, Some(before));
    assert!(!off.enabled);
    assert_eq!(off.preset, EffectPreset::Off);
    assert_eq!(off.restore, None);
    let (again, nothing) = off.select(EffectPreset::Off, before);
    assert_eq!(again, off);
    assert_eq!(nothing, None);
}

#[test]
fn toggle_turns_the_last_preset_back_on_and_off() {
    let before = live(1.0, 0.0, PitchMode::Auto);
    let (on, speed) = Fx::default().toggled(before);
    assert_eq!(on.preset, EffectPreset::SlowedReverb);
    assert_eq!(speed.map(|speed| speed.rate), Some(0.85));
    let (off, back) = on.toggled(live(0.85, 0.0, PitchMode::Auto));
    assert!(!off.enabled);
    assert_eq!(off.preset, EffectPreset::SlowedReverb);
    assert_eq!(back, Some(before));
    let (bass, _) = Fx {
        preset: EffectPreset::Bass,
        ..off
    }
    .toggled(before);
    assert_eq!(bass.preset, EffectPreset::Bass);
    assert_eq!(bass.bass_db, 8.0);
}

#[test]
fn a_manual_change_makes_the_preset_custom_and_keeps_the_restore_point() {
    let before = live(1.0, 0.0, PitchMode::Auto);
    let (slowed, _) = Fx::default().select(EffectPreset::SlowedReverb, before);
    let patch = FxPatch {
        reverb: Some(0.2),
        bass_db: Some(30.0),
        eight_d_hz: Some(f64::NAN),
        ..FxPatch::default()
    };
    let custom = slowed.manual(patch, live(0.85, 0.0, PitchMode::Auto));
    assert!(custom.enabled);
    assert_eq!(custom.preset, EffectPreset::Custom);
    assert_eq!(custom.restore, Some(before));
    assert_eq!(custom.reverb, 0.2);
    assert_eq!(custom.room, 0.75);
    assert_eq!(custom.bass_db, 12.0);
    assert_eq!(custom.eight_d_hz, 0.15);
}

#[test]
fn custom_keeps_the_sliders_and_does_not_touch_the_speed() {
    let before = live(1.4, 0.0, PitchMode::Auto);
    let tuned = Fx {
        reverb: 0.3,
        ..Fx::default()
    };
    let (custom, speed) = tuned.select(EffectPreset::Custom, before);
    assert_eq!(speed, None);
    assert_eq!(custom.reverb, 0.3);
    assert_eq!(custom.restore, Some(before));
}

#[test]
fn the_engine_hears_nothing_while_effects_are_off() {
    let fx = Fx {
        reverb: 0.5,
        eight_d: true,
        bass_db: 6.0,
        room: 0.9,
        ..Fx::default()
    };
    let quiet = fx.engine();
    assert_eq!(
        (quiet.reverb, quiet.eight_d, quiet.bass_db),
        (0.0, false, 0.0)
    );
    assert_eq!(quiet.room, 0.9);
    let loud = Fx {
        enabled: true,
        ..fx
    }
    .engine();
    assert_eq!((loud.reverb, loud.eight_d, loud.bass_db), (0.5, true, 6.0));
}

#[test]
fn only_off_is_free() {
    assert!(!EffectPreset::Off.needs_premium());
    assert!(EffectPreset::Custom.needs_premium());
    assert!(EffectPreset::Bass.needs_premium());
}

#[test]
fn warmth_defaults_on_old_json_and_clamps_on_patch() {
    let raw = r#"{"enabled":true,"preset":"custom","restore":null,"reverb":0.3,"room":0.6,"eightD":false,"eightDHz":0.15,"bassDb":0.0}"#;
    let fx: Fx = serde_json::from_str(raw).unwrap();
    assert_eq!(fx.warmth, 0.55);

    let clamped = fx.patched(FxPatch {
        warmth: Some(2.5),
        ..FxPatch::default()
    });
    assert_eq!(clamped.warmth, 1.0);
    assert_eq!(clamped.engine().warmth, 1.0);
}

use crate::common;

#[tokio::test]
async fn the_typescript_names_every_slice_and_method() {
    let (_dir, rig) = common::rig(false).await;
    let ts = rig.app.typescript();
    for name in [
        "sound.eq",
        "sound.effects",
        "sound.presets",
        "sound.track",
        "sound.tokens",
        "sound.catalog",
        "sound.select_effect",
        "sound.toggle_effects",
        "sound.set_fx",
        "sound.reset",
        "sound.set_eq_enabled",
        "sound.set_eq_band",
        "sound.eq_pointer",
        "sound.set_eq_preamp",
        "sound.apply_eq_preset",
        "sound.reset_eq",
        "sound.save_eq_preset",
        "sound.delete_eq_preset",
        "sound.import_eq",
        "sound.export_eq",
        "sound.import_eq_pick",
        "sound.save_eq_pick",
        "sound.remember",
        "sound.forget",
        "SoundEq",
        "SoundEffects",
        "SoundPresets",
        "SoundTokens",
        "SoundCatalog",
        "EffectPreset",
        "ReverbSpace",
        "ReverbPreset",
        "FxPatch",
        "EqImported",
    ] {
        assert!(ts.contains(name), "{name} is missing");
    }
    if let Ok(dir) = std::env::var("SC_TS_OUT") {
        let path = rig.app.write_typescript(dir.as_ref()).unwrap();
        println!("wrote {}", path.display());
    }
}

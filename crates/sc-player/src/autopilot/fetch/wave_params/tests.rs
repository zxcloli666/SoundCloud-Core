use sc_api::Call;
use sc_settings::WaveSeedItem;

use super::{WaveParams, apply_wave_params};
use crate::prefs::Prefs;
use crate::recommend::WavePreviewAsk;

fn query_map(call: &Call) -> Vec<(String, String)> {
    call.query.clone()
}

fn find_param<'a>(query: &'a [(String, String)], key: &str) -> Option<&'a str> {
    query
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
}

#[test]
fn defaults_omit_all_extended_wave_params() {
    let params = WaveParams::from_prefs(&Prefs::default());
    let call = apply_wave_params(Call::get("/recommendations/wave"), &params);
    let q = query_map(&call);
    assert_eq!(find_param(&q, "hide_listened"), Some("1"));
    assert_eq!(find_param(&q, "hide_liked"), Some("0"));
    for key in [
        "vibe",
        "energy",
        "mood",
        "focus",
        "source_balance",
        "era",
        "duration",
        "vocals",
        "exclude_genres",
        "exclude_languages",
        "avoid_tracks",
        "avoid_artists",
        "cluster",
    ] {
        assert_eq!(find_param(&q, key), None, "unexpected param {key}");
    }
}

#[test]
fn all_extended_params_serialize_with_exact_wire_format() {
    let prefs = Prefs {
        soundwave_vibe: "  late   night   drive  ".into(),
        soundwave_energy: 0.82,
        soundwave_mood: 0.15,
        soundwave_focus: 0.91,
        soundwave_source_balance: 0.0,
        soundwave_era: "fresh".into(),
        soundwave_duration: "short".into(),
        soundwave_vocals: "instrumental".into(),
        soundwave_exclude_genres: vec!["metal".into(), " pop ".into(), "metal".into()],
        soundwave_exclude_languages: vec!["de".into(), "fr".into()],
        soundwave_avoid_tracks: vec![
            WaveSeedItem {
                id: "t1".into(),
                title: "T1".into(),
                artist: String::new(),
                artwork_url: None,
            },
            WaveSeedItem {
                id: "t2".into(),
                title: "T2".into(),
                artist: String::new(),
                artwork_url: None,
            },
        ],
        soundwave_avoid_artists: vec![WaveSeedItem {
            id: "a1".into(),
            title: "A1".into(),
            artist: String::new(),
            artwork_url: None,
        }],
        soundwave_cluster: Some(0),
        ..Prefs::default()
    };
    let call = apply_wave_params(
        Call::get("/recommendations/wave"),
        &WaveParams::from_prefs(&prefs),
    );
    let q = query_map(&call);
    assert_eq!(find_param(&q, "vibe"), Some("late night drive"));
    assert_eq!(find_param(&q, "energy"), Some("0.82"));
    assert_eq!(find_param(&q, "mood"), Some("0.15"));
    assert_eq!(find_param(&q, "focus"), Some("0.91"));
    assert_eq!(find_param(&q, "source_balance"), Some("0.00"));
    assert_eq!(find_param(&q, "era"), Some("fresh"));
    assert_eq!(find_param(&q, "duration"), Some("short"));
    assert_eq!(find_param(&q, "vocals"), Some("instrumental"));
    assert_eq!(find_param(&q, "exclude_genres"), Some("metal,pop"));
    assert_eq!(find_param(&q, "exclude_languages"), Some("de,fr"));
    assert_eq!(find_param(&q, "avoid_tracks"), Some("t1,t2"));
    assert_eq!(find_param(&q, "avoid_artists"), Some("a1"));
    assert_eq!(find_param(&q, "cluster"), Some("0"));
}

#[test]
fn near_default_sliders_and_invalid_values_are_dropped() {
    let prefs = Prefs {
        soundwave_vibe: "   ".into(),
        soundwave_energy: 0.505,
        soundwave_mood: 0.495,
        soundwave_focus: f32::NAN,
        soundwave_source_balance: 0.5,
        soundwave_era: "ancient".into(),
        soundwave_duration: "epic".into(),
        soundwave_vocals: "whisper".into(),
        soundwave_cluster: Some(4),
        ..Prefs::default()
    };
    let call = apply_wave_params(
        Call::get("/recommendations/wave"),
        &WaveParams::from_prefs(&prefs),
    );
    let q = query_map(&call);
    for key in [
        "vibe",
        "energy",
        "mood",
        "focus",
        "source_balance",
        "era",
        "duration",
        "vocals",
        "cluster",
    ] {
        assert_eq!(find_param(&q, key), None, "unexpected param {key}");
    }
}

#[test]
fn preview_overrides_and_clears_cluster() {
    let prefs = Prefs {
        soundwave_vibe: "saved".into(),
        soundwave_energy: 0.8,
        soundwave_cluster: Some(2),
        ..Prefs::default()
    };

    let ask: WavePreviewAsk = serde_json::from_value(serde_json::json!({
        "vibe": "rainy synth",
        "mood": 0.25,
        "focus": 0.75,
        "source_balance": 0.9,
        "era": "classic",
        "duration": "long",
        "vocals": "vocal",
        "exclude_genres": ["dubstep"],
        "exclude_languages": ["es"],
        "avoid_tracks": ["t9", { "id": "t10", "title": "T10" }],
        "avoid_artists": [{ "id": "a9", "title": "A9" }],
        "cluster": 7
    }))
    .unwrap();
    let call = apply_wave_params(
        Call::get("/recommendations/wave/preview"),
        &WaveParams::with_preview(&ask, &prefs),
    );
    let q = query_map(&call);
    assert_eq!(find_param(&q, "vibe"), Some("rainy synth"));
    assert_eq!(find_param(&q, "energy"), Some("0.80"));
    assert_eq!(find_param(&q, "mood"), Some("0.25"));
    assert_eq!(find_param(&q, "focus"), Some("0.75"));
    assert_eq!(find_param(&q, "source_balance"), Some("0.90"));
    assert_eq!(find_param(&q, "era"), Some("classic"));
    assert_eq!(find_param(&q, "duration"), Some("long"));
    assert_eq!(find_param(&q, "vocals"), Some("vocal"));
    assert_eq!(find_param(&q, "exclude_genres"), Some("dubstep"));
    assert_eq!(find_param(&q, "exclude_languages"), Some("es"));
    assert_eq!(find_param(&q, "avoid_tracks"), Some("t9,t10"));
    assert_eq!(find_param(&q, "avoid_artists"), Some("a9"));
    assert_eq!(find_param(&q, "cluster"), Some("3"));

    let clear_ask: WavePreviewAsk =
        serde_json::from_value(serde_json::json!({ "clear_cluster": true })).unwrap();
    let cleared = apply_wave_params(
        Call::get("/recommendations/wave/preview"),
        &WaveParams::with_preview(&clear_ask, &prefs),
    );
    assert_eq!(find_param(&query_map(&cleared), "cluster"), None);
}

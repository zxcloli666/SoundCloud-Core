use sc_api::Call;
use sc_settings::{Settings, WaveSeedItem};

use crate::library::TastePrefs;

use super::{TasteSnapshot, apply_taste_query};

fn find_param<'a>(call: &'a Call, key: &str) -> Option<&'a str> {
    call.query
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
}

#[test]
fn taste_query_defaults_omit_extended_params() {
    let snapshot = TasteSnapshot::from_settings(&Settings::default());
    let call = apply_taste_query(Call::get("/recommendations"), &snapshot, true);
    assert_eq!(find_param(&call, "hide_listened"), Some("1"));
    assert_eq!(find_param(&call, "hide_liked"), Some("0"));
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
        assert_eq!(find_param(&call, key), None, "unexpected param {key}");
    }
}

#[test]
fn taste_query_emits_all_extended_params_for_home_only() {
    let settings = Settings {
        soundwave_vibe: "  neon   night  ".into(),
        soundwave_energy: 0.9,
        soundwave_mood: 0.2,
        soundwave_focus: 0.85,
        soundwave_source_balance: 0.1,
        soundwave_era: "new".into(),
        soundwave_duration: "medium".into(),
        soundwave_vocals: "instrumental".into(),
        soundwave_exclude_genres: vec!["jazz".into(), "blues".into()],
        soundwave_exclude_languages: vec!["ru".into(), "en".into()],
        soundwave_avoid_tracks: vec![WaveSeedItem {
            id: "t1".into(),
            title: "T1".into(),
            artist: String::new(),
            artwork_url: None,
        }],
        soundwave_avoid_artists: vec![WaveSeedItem {
            id: "a1".into(),
            title: "A1".into(),
            artist: String::new(),
            artwork_url: None,
        }],
        soundwave_cluster: Some(3),
        ..Settings::default()
    };
    let snapshot = TasteSnapshot::from_settings(&settings);

    let home = apply_taste_query(Call::get("/recommendations"), &snapshot, true);
    assert_eq!(find_param(&home, "vibe"), Some("neon night"));
    assert_eq!(find_param(&home, "energy"), Some("0.90"));
    assert_eq!(find_param(&home, "mood"), Some("0.20"));
    assert_eq!(find_param(&home, "focus"), Some("0.85"));
    assert_eq!(find_param(&home, "source_balance"), Some("0.10"));
    assert_eq!(find_param(&home, "era"), Some("new"));
    assert_eq!(find_param(&home, "duration"), Some("medium"));
    assert_eq!(find_param(&home, "vocals"), Some("instrumental"));
    assert_eq!(find_param(&home, "exclude_genres"), Some("blues,jazz"));
    assert_eq!(find_param(&home, "exclude_languages"), Some("en,ru"));
    assert_eq!(find_param(&home, "avoid_tracks"), Some("t1"));
    assert_eq!(find_param(&home, "avoid_artists"), Some("a1"));
    assert_eq!(find_param(&home, "cluster"), Some("3"));

    let non_home = apply_taste_query(Call::get("/recommendations/similar"), &snapshot, false);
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
        assert_eq!(find_param(&non_home, key), None, "unexpected param {key}");
    }
}

#[test]
fn taste_prefs_equality_detects_every_extended_field() {
    let base = TastePrefs::from_settings(&Settings::default());
    let changes: Vec<Settings> = vec![
        Settings {
            soundwave_vibe: "chill".into(),
            ..Settings::default()
        },
        Settings {
            soundwave_energy: 0.7,
            ..Settings::default()
        },
        Settings {
            soundwave_mood: 0.3,
            ..Settings::default()
        },
        Settings {
            soundwave_focus: 0.8,
            ..Settings::default()
        },
        Settings {
            soundwave_source_balance: 0.2,
            ..Settings::default()
        },
        Settings {
            soundwave_era: "classic".into(),
            ..Settings::default()
        },
        Settings {
            soundwave_duration: "long".into(),
            ..Settings::default()
        },
        Settings {
            soundwave_vocals: "vocal".into(),
            ..Settings::default()
        },
        Settings {
            soundwave_exclude_genres: vec!["pop".into()],
            ..Settings::default()
        },
        Settings {
            soundwave_exclude_languages: vec!["ru".into()],
            ..Settings::default()
        },
        Settings {
            soundwave_avoid_tracks: vec![WaveSeedItem {
                id: "t1".into(),
                title: "T1".into(),
                artist: String::new(),
                artwork_url: None,
            }],
            ..Settings::default()
        },
        Settings {
            soundwave_avoid_artists: vec![WaveSeedItem {
                id: "a1".into(),
                title: "A1".into(),
                artist: String::new(),
                artwork_url: None,
            }],
            ..Settings::default()
        },
        Settings {
            soundwave_cluster: Some(1),
            ..Settings::default()
        },
    ];
    for (idx, changed) in changes.iter().enumerate() {
        assert_ne!(
            base,
            TastePrefs::from_settings(changed),
            "field change {idx} must trigger TastePrefs inequality"
        );
    }
}

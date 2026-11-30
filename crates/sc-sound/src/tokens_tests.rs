use crate::fx::EffectPreset;
use crate::tokens::{
    SoundSnapshot, SoundToken, format_gain, format_pitch, format_rate, shapes_sound, sound_tokens,
    speaks_for_itself,
};

fn ids(snapshot: SoundSnapshot) -> Vec<&'static str> {
    sound_tokens(&snapshot)
        .iter()
        .map(|token| match token {
            SoundToken::Fx { .. } => "fx",
            SoundToken::Sleep => "sleep",
            SoundToken::Rate { .. } => "rate",
            SoundToken::Pitch { .. } => "pitch",
            SoundToken::Loop => "loop",
            SoundToken::Eq => "eq",
        })
        .collect()
}

fn quiet() -> SoundSnapshot {
    SoundSnapshot::quiet()
}

#[test]
fn a_resting_player_has_no_tokens() {
    assert!(ids(quiet()).is_empty());
    assert!(
        ids(SoundSnapshot {
            pitch: Some(0.0),
            ..quiet()
        })
        .is_empty()
    );
}

#[test]
fn the_rate_of_an_effect_is_part_of_the_effect_until_it_is_changed_by_hand() {
    let slowed = Some(EffectPreset::SlowedReverb);
    assert_eq!(
        ids(SoundSnapshot {
            fx: slowed,
            rate: 0.85,
            ..quiet()
        }),
        ["fx"]
    );
    assert_eq!(
        ids(SoundSnapshot {
            fx: slowed,
            rate: 0.9,
            ..quiet()
        }),
        ["fx", "rate"]
    );
    assert_eq!(
        ids(SoundSnapshot {
            rate: 0.85,
            ..quiet()
        }),
        ["rate"]
    );
}

#[test]
fn tokens_with_words_come_before_bare_icons() {
    let all = SoundSnapshot {
        fx: Some(EffectPreset::Bass),
        eq: true,
        rate: 1.25,
        pitch: Some(-2.0),
        sleep: true,
        looped: true,
    };
    assert_eq!(ids(all), ["fx", "sleep", "rate", "pitch", "loop", "eq"]);
    let icons = sound_tokens(&SoundSnapshot {
        eq: true,
        looped: true,
        ..quiet()
    });
    assert!(!speaks_for_itself(&icons));
    let sleepy = sound_tokens(&SoundSnapshot {
        eq: true,
        sleep: true,
        ..quiet()
    });
    assert!(speaks_for_itself(&sleepy));
}

#[test]
fn sleep_and_loop_alone_do_not_count_as_a_changed_sound() {
    let kept = sound_tokens(&SoundSnapshot {
        sleep: true,
        looped: true,
        ..quiet()
    });
    assert!(!shapes_sound(&kept));
    let tuned = sound_tokens(&SoundSnapshot {
        sleep: true,
        eq: true,
        ..quiet()
    });
    assert!(shapes_sound(&tuned));
}

#[test]
fn rate_and_pitch_read_without_trailing_zeros() {
    assert_eq!(format_rate(1.0), "1x");
    assert_eq!(format_rate(0.85), "0.85x");
    assert_eq!(format_rate(1.5), "1.5x");
    assert_eq!(format_pitch(0.0), "0");
    assert_eq!(format_pitch(2.0), "+2");
    assert_eq!(format_pitch(-2.8), "-2.8");
    assert_eq!(format_gain(3.5), "+3.5");
    assert_eq!(format_gain(-0.04), "0");
    assert_eq!(format_gain(0.0), "0");
}

#[test]
fn a_rate_token_carries_its_text() {
    let tokens = sound_tokens(&SoundSnapshot {
        rate: 1.25,
        pitch: Some(-1.5),
        ..quiet()
    });
    assert_eq!(
        tokens,
        [
            SoundToken::Rate {
                rate: 1.25,
                text: "1.25x".into()
            },
            SoundToken::Pitch {
                semitones: -1.5,
                text: "-1.5".into()
            },
        ]
    );
    let json = serde_json::to_value(&tokens[0]).unwrap();
    assert_eq!(json["id"], "rate");
}

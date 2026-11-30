use crate::eq::Equalizer;
use crate::fx::Fx;
use crate::speed::Speed;
use crate::track::{Active, TRACK_SOUND_CAP, TrackSound, Tracks};

fn sound(used_at: u64) -> TrackSound {
    TrackSound {
        speed: Speed::default(),
        eq: Equalizer::default(),
        fx: Fx::default(),
        used_at,
    }
}

fn urn(id: usize) -> String {
    format!("soundcloud:tracks:{id}")
}

#[test]
fn the_oldest_override_goes_when_the_cap_is_passed() {
    let mut tracks = Tracks::default();
    for id in 0..TRACK_SOUND_CAP {
        tracks.overrides.insert(urn(id), sound(id as u64 + 1));
    }
    tracks.keep(&urn(9999), sound(0));
    assert_eq!(tracks.overrides.len(), TRACK_SOUND_CAP);
    assert!(!tracks.overrides.contains_key(&urn(0)));
    assert!(tracks.overrides.contains_key(&urn(1)));
    assert!(tracks.overrides.contains_key(&urn(9999)));
}

#[test]
fn the_kept_override_survives_even_with_the_oldest_stamp() {
    let mut tracks = Tracks::default();
    let future = u64::MAX / 2;
    for id in 0..TRACK_SOUND_CAP {
        tracks.overrides.insert(urn(id), sound(future));
    }
    tracks.keep(&urn(9999), sound(0));
    assert_eq!(tracks.overrides.len(), TRACK_SOUND_CAP);
    assert!(tracks.overrides.contains_key(&urn(9999)));
}

#[test]
fn keeping_refreshes_the_stamp() {
    let mut tracks = Tracks::default();
    tracks.keep(&urn(1), sound(5));
    assert!(tracks.overrides[&urn(1)].used_at > 5);
}

#[test]
fn only_the_active_track_has_a_current_override() {
    let mut tracks = Tracks::default();
    tracks.keep(&urn(1), sound(1));
    assert!(tracks.current().is_none());
    tracks.active = Some(Active {
        urn: urn(1),
        baseline: Speed::default(),
    });
    assert!(tracks.current().is_some());
    tracks.active = Some(Active {
        urn: urn(2),
        baseline: Speed::default(),
    });
    assert!(tracks.current().is_none());
}

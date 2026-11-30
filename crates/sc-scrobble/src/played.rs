use sc_model::Track;
use sc_model::display::{artist_display, display_title};

#[derive(Debug, Clone, PartialEq)]
pub struct PlayedTrack {
    pub urn: String,
    pub artist: String,
    pub title: String,
    pub duration_secs: f64,
    pub url: Option<String>,
}

impl PlayedTrack {
    pub fn of(track: &Track, heard: Option<&Track>) -> Self {
        let heard = heard.unwrap_or(track);
        let artist = artist_display(track).primary;
        Self {
            urn: track.urn.clone(),
            artist: if artist.is_empty() {
                track.user.username.clone()
            } else {
                artist
            },
            title: display_title(track),
            duration_secs: f64::from(heard.full_duration.unwrap_or(heard.duration)) / 1000.0,
            url: track.permalink_url.clone(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Playback {
    pub position: f64,
    pub playing: bool,
    pub duration: f64,
}

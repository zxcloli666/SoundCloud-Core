use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use sc_net::Net;
use serde_json::{Value, json};

use crate::error::ApiError;
use crate::http::{self, Reply};
use crate::stored::{Profile, Scrobble};

const UNRESERVED: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');
const CLIENT: &str = "SoundCloud Desktop";
pub const BATCH: usize = 50;

#[derive(Clone)]
pub struct Listenbrainz {
    net: Net,
    api: String,
    site: String,
    version: String,
}

#[derive(Clone, Copy)]
pub enum ListenType {
    PlayingNow,
    Single,
    Import,
}

impl ListenType {
    fn as_str(self) -> &'static str {
        match self {
            Self::PlayingNow => "playing_now",
            Self::Single => "single",
            Self::Import => "import",
        }
    }

    pub fn for_batch(len: usize) -> Self {
        if len > 1 { Self::Import } else { Self::Single }
    }
}

fn authorization(token: &str) -> (String, String) {
    ("authorization".into(), format!("Token {}", token.trim()))
}

fn read(reply: Reply) -> Result<Value, ApiError> {
    if reply.status >= 400 {
        return Err(ApiError::from_status(reply.status, &reply.text));
    }
    Ok(serde_json::from_str(&reply.text).unwrap_or(Value::Null))
}

fn listen(track: &Scrobble, kind: ListenType, version: &str) -> Value {
    let mut info = json!({
        "media_player": CLIENT,
        "submission_client": CLIENT,
        "submission_client_version": version,
        "music_service": "soundcloud.com",
        "music_service_name": "SoundCloud",
    });
    if let Some(duration) = track.duration_secs {
        info["duration_ms"] = json!(u64::from(duration) * 1000);
    }
    if let Some(url) = &track.url {
        info["origin_url"] = json!(url);
    }
    let mut listen = json!({
        "track_metadata": {
            "artist_name": track.artist,
            "track_name": track.title,
            "additional_info": info,
        }
    });
    if !matches!(kind, ListenType::PlayingNow) {
        listen["listened_at"] = json!(track.timestamp);
    }
    listen
}

pub fn payload(tracks: &[Scrobble], kind: ListenType, version: &str) -> Value {
    json!({
        "listen_type": kind.as_str(),
        "payload": tracks.iter().map(|t| listen(t, kind, version)).collect::<Vec<_>>(),
    })
}

impl Listenbrainz {
    pub fn new(net: Net, api: &str, site: &str, version: &str) -> Self {
        Self {
            net,
            api: api.into(),
            site: site.into(),
            version: version.into(),
        }
    }

    pub async fn validate(&self, token: &str) -> Result<String, ApiError> {
        let url = format!("{}/validate-token", self.api);
        let reply = http::send(&self.net, "GET", url, vec![authorization(token)], None).await?;
        let value = read(reply)?;
        if value.get("valid").and_then(Value::as_bool) != Some(true) {
            return Err(ApiError::Session);
        }
        value
            .get("user_name")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or(ApiError::Session)
    }

    pub async fn profile(&self, name: &str) -> Result<Profile, ApiError> {
        let encoded = utf8_percent_encode(name, UNRESERVED).to_string();
        let url = format!("{}/user/{encoded}/listen-count", self.api);
        let value = read(http::send(&self.net, "GET", url, Vec::new(), None).await?)?;
        Ok(Profile {
            name: name.to_owned(),
            url: Some(format!("{}/{encoded}/", self.site)),
            image: None,
            playcount: value
                .get("payload")
                .and_then(|p| p.get("count"))
                .and_then(Value::as_u64),
            since: None,
        })
    }

    pub async fn submit(
        &self,
        token: &str,
        tracks: &[Scrobble],
        kind: ListenType,
    ) -> Result<(), ApiError> {
        let body = payload(tracks, kind, &self.version).to_string();
        let headers = vec![
            authorization(token),
            ("content-type".into(), "application/json".into()),
        ];
        let url = format!("{}/submit-listens", self.api);
        let reply = http::send(&self.net, "POST", url, headers, Some(body)).await?;
        read(reply).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track() -> Scrobble {
        Scrobble {
            artist: "Artist".into(),
            title: "Song".into(),
            timestamp: 1_700_000_000,
            duration_secs: Some(200),
            url: Some("https://soundcloud.com/a/song".into()),
        }
    }

    #[test]
    fn playing_now_has_no_timestamp() {
        let body = payload(&[track()], ListenType::PlayingNow, "1.0.0");
        assert_eq!(body["listen_type"], "playing_now");
        assert!(body["payload"][0].get("listened_at").is_none());
    }

    #[test]
    fn listens_carry_timestamp_and_metadata() {
        let body = payload(&[track(), track()], ListenType::for_batch(2), "1.0.0");
        assert_eq!(body["listen_type"], "import");
        let first = &body["payload"][0];
        assert_eq!(first["listened_at"], 1_700_000_000);
        assert_eq!(first["track_metadata"]["artist_name"], "Artist");
        assert_eq!(
            first["track_metadata"]["additional_info"]["duration_ms"],
            200_000
        );
        assert_eq!(
            first["track_metadata"]["additional_info"]["submission_client_version"],
            "1.0.0"
        );
    }
}

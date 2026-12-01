use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::time::Duration;

use sc_net::Net;
use serde_json::Value;

use crate::failure::{Failure, ImportFailureCode};
use crate::http;
use crate::save::segment;
use crate::types::{YmLibrary, YmPlaylistInfo};

use super::ym_link::YmRef;
use super::{Cancel, ExtList, ExtTrack, OnRead};

const TRACKS_PER_REQUEST: usize = 50;
const TRACKS_ATTEMPTS: u32 = 3;
const DIRECT_SHARE: usize = 9;

pub(crate) struct Ym<'a> {
    pub net: &'a Net,
    pub base: &'a str,
    pub retry_pause: Duration,
    pub token: Option<&'a str>,
    pub cancel: &'a Cancel,
}

pub fn clean_token(raw: &str) -> String {
    let raw = raw.trim();
    match raw.split_once("access_token=") {
        Some((_, rest)) => rest
            .split(['&', '#', ' '])
            .next()
            .unwrap_or(rest)
            .to_string(),
        None => raw.to_string(),
    }
}

fn text<'a>(value: &'a Value, pointer: &str) -> Option<&'a str> {
    value.pointer(pointer).and_then(Value::as_str)
}

fn id_of(value: &Value) -> Option<String> {
    let raw = match value {
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.clone(),
        _ => return None,
    };
    raw.split(':').next().map(str::to_string)
}

fn items<'a>(value: &'a Value, pointer: &str) -> &'a [Value] {
    value
        .pointer(pointer)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn to_track(track: &Value) -> Option<ExtTrack> {
    let title = text(track, "/title").unwrap_or("").trim();
    let version = text(track, "/version").unwrap_or("").trim();
    let artist = text(track, "/artists/0/name").unwrap_or("").trim();
    if title.is_empty() && artist.is_empty() {
        return None;
    }
    let title = if !version.is_empty() && !title.to_lowercase().contains(&version.to_lowercase()) {
        format!("{title} ({version})")
    } else {
        title.to_string()
    };
    Some(ExtTrack {
        artist: artist.to_string(),
        title,
        duration_ms: track.get("durationMs").and_then(Value::as_u64),
    })
}

fn liked_at(track: &Value) -> Option<chrono::DateTime<chrono::FixedOffset>> {
    chrono::DateTime::parse_from_rfc3339(text(track, "/timestamp")?).ok()
}

fn newest_first(tracks: &[Value]) -> Vec<String> {
    let mut sorted: Vec<&Value> = tracks.iter().collect();
    if sorted.iter().all(|track| liked_at(track).is_some()) {
        sorted.sort_by_key(|track| std::cmp::Reverse(liked_at(track)));
    }
    sorted
        .into_iter()
        .filter_map(|track| id_of(&track["id"]))
        .collect()
}

impl Ym<'_> {
    async fn get(&self, path: &str) -> Result<Value, Failure> {
        let base = self.base.trim_end_matches('/');
        let mut headers = vec![
            ("User-Agent".to_string(), "Yandex-Music-API".to_string()),
            (
                "X-Yandex-Music-Client".to_string(),
                "YandexMusicAndroid/24023621".to_string(),
            ),
        ];
        if let Some(token) = self.token {
            headers.push(("Authorization".to_string(), format!("OAuth {token}")));
        }
        let resp = http::get(self.net, format!("{base}{path}"), headers, self.cancel)
            .await
            .map_err(|error| Failure::new(ImportFailureCode::YmUnavailable, error))?;
        let code = match resp.status {
            401 | 403 => ImportFailureCode::YmTokenInvalid,
            404 => ImportFailureCode::SourceNotFound,
            _ => ImportFailureCode::YmUnavailable,
        };
        if !(200..300).contains(&resp.status) {
            return Err(Failure::new(code, format!("HTTP {}", resp.status)));
        }
        resp.json()
            .map_err(|error| Failure::new(ImportFailureCode::YmUnavailable, error.to_string()))
    }

    async fn uid(&self) -> Result<i64, Failure> {
        let account = self.get("/account/status").await?;
        account
            .pointer("/result/account/uid")
            .and_then(Value::as_i64)
            .ok_or_else(|| {
                Failure::new(
                    ImportFailureCode::YmTokenInvalid,
                    "account status has no user id",
                )
            })
    }

    pub async fn library(&self) -> Result<YmLibrary, Failure> {
        let uid = self.uid().await?;
        let lists = self.get(&format!("/users/{uid}/playlists/list")).await?;
        let playlists = items(&lists, "/result")
            .iter()
            .filter_map(|list| {
                Some(YmPlaylistInfo {
                    kind: id_of(&list["kind"])?,
                    title: text(list, "/title")?.to_string(),
                    track_count: list["trackCount"].as_u64().unwrap_or(0) as usize,
                })
            })
            .collect();
        Ok(YmLibrary {
            owner: uid.to_string(),
            playlists,
        })
    }

    pub async fn likes(&self, on_read: OnRead<'_>) -> Result<ExtList, Failure> {
        let uid = self.uid().await?;
        let likes = self.get(&format!("/users/{uid}/likes/tracks")).await?;
        let ids = newest_first(items(&likes, "/result/library/tracks"));
        let tracks = self.resolve(&ids, on_read).await?;
        if tracks.is_empty() && !self.cancel.load(Ordering::Relaxed) {
            return Err(Failure::new(ImportFailureCode::SourceEmpty, "no tracks"));
        }
        Ok(ExtList {
            title: String::new(),
            tracks,
            partial: false,
        })
    }

    pub async fn fetch(&self, source: &YmRef, on_read: OnRead<'_>) -> Result<ExtList, Failure> {
        let list = match source {
            YmRef::UserPlaylist { owner, kind } => {
                let playlist = self
                    .get(&format!(
                        "/users/{}/playlists/{}",
                        segment(owner),
                        segment(kind)
                    ))
                    .await?;
                self.playlist_list(&playlist, on_read).await?
            }
            YmRef::Playlist { uuid } => {
                let playlist = self.get(&format!("/playlist/{uuid}")).await?;
                self.playlist_list(&playlist, on_read).await?
            }
            YmRef::Album { id } => {
                let album = self.get(&format!("/albums/{id}/with-tracks")).await?;
                let tracks = items(&album, "/result/volumes")
                    .iter()
                    .flat_map(|volume| volume.as_array().into_iter().flatten())
                    .filter_map(to_track)
                    .collect();
                ExtList {
                    title: text(&album, "/result/title").unwrap_or("").to_string(),
                    tracks,
                    partial: false,
                }
            }
            YmRef::Track { id } => {
                let found = self.get(&format!("/tracks/{id}")).await?;
                let tracks: Vec<ExtTrack> = items(&found, "/result")
                    .iter()
                    .filter_map(to_track)
                    .collect();
                ExtList {
                    title: tracks.first().map(ExtTrack::label).unwrap_or_default(),
                    tracks,
                    partial: false,
                }
            }
        };
        if list.tracks.is_empty() && !self.cancel.load(Ordering::Relaxed) {
            return Err(Failure::new(ImportFailureCode::SourceEmpty, "no tracks"));
        }
        Ok(list)
    }

    async fn playlist_list(
        &self,
        playlist: &Value,
        on_read: OnRead<'_>,
    ) -> Result<ExtList, Failure> {
        let entries = items(playlist, "/result/tracks");
        let direct: Vec<ExtTrack> = entries
            .iter()
            .filter_map(|entry| to_track(&entry["track"]))
            .collect();
        let tracks = if !direct.is_empty() && direct.len() >= entries.len() * DIRECT_SHARE / 10 {
            direct
        } else {
            let ids: Vec<String> = entries
                .iter()
                .filter_map(|entry| id_of(&entry["id"]).or_else(|| id_of(&entry["track"]["id"])))
                .collect();
            self.resolve(&ids, on_read).await?
        };
        Ok(ExtList {
            title: text(playlist, "/result/title").unwrap_or("").to_string(),
            tracks,
            partial: false,
        })
    }

    async fn resolve(&self, ids: &[String], on_read: OnRead<'_>) -> Result<Vec<ExtTrack>, Failure> {
        let mut found: HashMap<String, ExtTrack> = HashMap::new();
        for chunk in ids.chunks(TRACKS_PER_REQUEST) {
            if self.cancel.load(Ordering::Relaxed) {
                break;
            }
            let reply = self
                .tracks_with_retry(
                    &chunk
                        .iter()
                        .map(|id| segment(id))
                        .collect::<Vec<_>>()
                        .join(","),
                )
                .await?;
            for track in items(&reply, "/result") {
                if let (Some(id), Some(track)) = (id_of(&track["id"]), to_track(track)) {
                    found.insert(id, track);
                }
            }
            on_read(found.len(), ids.len());
        }
        Ok(ids.iter().filter_map(|id| found.remove(id)).collect())
    }

    async fn tracks_with_retry(&self, ids: &str) -> Result<Value, Failure> {
        let path = format!("/tracks?trackIds={ids}");
        let mut attempt = 0;
        loop {
            match self.get(&path).await {
                Err(failure) if failure.code == ImportFailureCode::YmTokenInvalid => {
                    return Err(failure);
                }
                Err(failure)
                    if attempt + 1 >= TRACKS_ATTEMPTS || self.cancel.load(Ordering::Relaxed) =>
                {
                    return Err(failure);
                }
                Err(_) => {
                    attempt += 1;
                    let pause = self.retry_pause * attempt;
                    if !pause.is_zero() {
                        tokio::time::sleep(pause).await;
                    }
                }
                Ok(reply) => return Ok(reply),
            }
        }
    }
}

#[cfg(test)]
#[path = "ym_tests.rs"]
mod tests;

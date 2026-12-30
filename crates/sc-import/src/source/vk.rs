use std::sync::atomic::Ordering;
use std::time::Duration;

use sc_net::Net;
use serde_json::Value;

use crate::failure::{Failure, ImportFailureCode};
use crate::http;
use crate::types::VkLibrary;

use super::vk_parse::{map_vk_error, to_playlist, to_track};
use super::{Cancel, ExtList, ExtTrack, OnRead};

pub use super::vk_parse::clean_token;

const API_VERSION: &str = "5.199";
const VK_USER_AGENT: &str = "KateMobileAndroid/56 lite-460 (Android 4.4.2; SDK 19; x86; unknown Android SDK built for x86; en)";
const PLAYLIST_PAGE: usize = 100;
const TRACK_PAGE: usize = 200;
const MAX_PAGES: usize = 100;
const API_ATTEMPTS: u32 = 3;

pub(crate) struct Vk<'a> {
    pub net: &'a Net,
    pub base: &'a str,
    pub retry_pause: Duration,
    pub token: &'a str,
    pub cancel: &'a Cancel,
}

fn items_of(response: &Value) -> &[Value] {
    response["items"].as_array().map_or(&[], Vec::as_slice)
}

fn total_of(response: &Value) -> usize {
    response["count"].as_u64().unwrap_or(0) as usize
}

impl Vk<'_> {
    async fn call(&self, method: &str, params: &[(&str, String)]) -> Result<Value, Failure> {
        let base = self.base.trim_end_matches('/');
        let url = format!("{base}/{method}");
        let mut attempt = 0;
        loop {
            if self.cancel.load(Ordering::Relaxed) {
                return Err(Failure::unavailable("cancelled"));
            }
            let headers = vec![
                ("User-Agent".to_string(), VK_USER_AGENT.to_string()),
                (
                    "Authorization".to_string(),
                    format!("Bearer {}", self.token),
                ),
            ];
            let mut fields: Vec<(&str, &str)> = Vec::with_capacity(params.len() + 2);
            fields.push(("access_token", self.token));
            fields.push(("v", API_VERSION));
            for (k, v) in params {
                fields.push((k, v.as_str()));
            }
            let reply = http::post_form(self.net, url.clone(), headers, &fields, self.cancel).await;
            let (failure, retry) = match reply {
                Ok(resp) if (200..300).contains(&resp.status) => {
                    let parsed: Value = resp.json().map_err(|error| {
                        Failure::new(ImportFailureCode::SourceUnparsed, error.to_string())
                    })?;
                    if let Some(error) = parsed.get("error") {
                        map_vk_error(error)
                    } else if let Some(response) = parsed.get("response") {
                        return Ok(response.clone());
                    } else {
                        return Err(Failure::new(
                            ImportFailureCode::SourceUnparsed,
                            format!("vk {method} missing response"),
                        ));
                    }
                }
                Ok(resp) if resp.status == 401 || resp.status == 403 => {
                    return Err(Failure::token_invalid(
                        resp.status,
                        format!("vk HTTP {}", resp.status),
                    ));
                }
                Ok(resp) => (
                    Failure::with_status(
                        ImportFailureCode::SourceUnavailable,
                        resp.status,
                        format!("vk HTTP {}", resp.status),
                    ),
                    resp.status == 429 || resp.status >= 500,
                ),
                Err(error) => (Failure::unavailable(error), true),
            };
            attempt += 1;
            if !retry || attempt >= API_ATTEMPTS || self.cancel.load(Ordering::Relaxed) {
                return Err(failure);
            }
            let pause = self.retry_pause * attempt;
            if !pause.is_zero() {
                tokio::time::sleep(pause).await;
            }
        }
    }

    async fn me(&self) -> Result<(i64, Option<String>), Failure> {
        let resp = self.call("users.get", &[]).await?;
        let user = resp
            .as_array()
            .and_then(|list| list.first())
            .ok_or_else(|| Failure::token_invalid(401, "vk users.get returned no user"))?;
        let id = user["id"]
            .as_i64()
            .ok_or_else(|| Failure::token_invalid(401, "vk user has no id"))?;
        let first = user["first_name"].as_str().unwrap_or("").trim();
        let last = user["last_name"].as_str().unwrap_or("").trim();
        let full = format!("{first} {last}").trim().to_string();
        let display_name = (!full.is_empty()).then_some(full);
        Ok((id, display_name))
    }

    pub async fn library(&self) -> Result<VkLibrary, Failure> {
        let (owner_id, display_name) = self.me().await?;
        let mut playlists = Vec::new();
        let mut offset = 0usize;
        for _ in 0..MAX_PAGES {
            if self.cancel.load(Ordering::Relaxed) {
                return Err(Failure::unavailable("cancelled"));
            }
            let params = [
                ("owner_id", owner_id.to_string()),
                ("count", PLAYLIST_PAGE.to_string()),
                ("offset", offset.to_string()),
            ];
            let page = self.call("audio.getPlaylists", &params).await?;
            let items = items_of(&page);
            if items.is_empty() {
                break;
            }
            playlists.extend(items.iter().filter_map(to_playlist));
            offset += items.len();
            let total = total_of(&page);
            if items.len() < PLAYLIST_PAGE || (total > 0 && offset >= total) {
                break;
            }
        }
        Ok(VkLibrary {
            owner_id,
            display_name,
            playlists,
        })
    }

    pub async fn likes(&self, on_read: OnRead<'_>) -> Result<ExtList, Failure> {
        let tracks = self.fetch_audio(&[], on_read).await?;
        Ok(ExtList {
            title: String::new(),
            tracks,
            partial: false,
        })
    }

    pub async fn playlist(
        &self,
        owner_id: i64,
        playlist_id: i64,
        access_key: Option<&str>,
        title: Option<&str>,
        on_read: OnRead<'_>,
    ) -> Result<ExtList, Failure> {
        let mut params = vec![
            ("owner_id", owner_id.to_string()),
            ("album_id", playlist_id.to_string()),
        ];
        if let Some(key) = access_key.map(str::trim).filter(|k| !k.is_empty()) {
            params.push(("access_key", key.to_string()));
        }
        let resolved_title = match title.map(str::trim).filter(|t| !t.is_empty()) {
            Some(given) => given.to_string(),
            None => self
                .fetch_playlist_title(owner_id, playlist_id, access_key)
                .await
                .unwrap_or_default(),
        };
        let tracks = self.fetch_audio(&params, on_read).await?;
        Ok(ExtList {
            title: resolved_title,
            tracks,
            partial: false,
        })
    }

    async fn fetch_playlist_title(
        &self,
        owner_id: i64,
        playlist_id: i64,
        access_key: Option<&str>,
    ) -> Option<String> {
        let mut params = vec![
            ("owner_id", owner_id.to_string()),
            ("playlist_id", playlist_id.to_string()),
        ];
        if let Some(key) = access_key.map(str::trim).filter(|k| !k.is_empty()) {
            params.push(("access_key", key.to_string()));
        }
        let resp = self.call("audio.getPlaylistById", &params).await.ok()?;
        resp["title"]
            .as_str()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(str::to_string)
    }

    async fn fetch_audio(
        &self,
        base_params: &[(&str, String)],
        on_read: OnRead<'_>,
    ) -> Result<Vec<ExtTrack>, Failure> {
        let mut tracks = Vec::new();
        let mut offset = 0usize;
        for _ in 0..MAX_PAGES {
            if self.cancel.load(Ordering::Relaxed) {
                break;
            }
            let mut params = base_params.to_vec();
            params.push(("count", TRACK_PAGE.to_string()));
            params.push(("offset", offset.to_string()));
            let page = self.call("audio.get", &params).await?;
            let items = items_of(&page);
            if items.is_empty() {
                break;
            }
            tracks.extend(items.iter().filter_map(to_track));
            offset += items.len();
            let total = total_of(&page);
            on_read(tracks.len(), total.max(tracks.len()));
            if items.len() < TRACK_PAGE || (total > 0 && offset >= total) {
                break;
            }
        }
        if tracks.is_empty() && !self.cancel.load(Ordering::Relaxed) {
            return Err(Failure::new(ImportFailureCode::SourceEmpty, "no tracks"));
        }
        Ok(tracks)
    }
}

#[cfg(test)]
#[path = "vk_tests.rs"]
mod tests;

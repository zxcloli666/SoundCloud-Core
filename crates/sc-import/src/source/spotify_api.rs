use std::sync::atomic::Ordering;
use std::time::Duration;

use sc_net::Net;
use serde_json::Value;

use crate::failure::{Failure, ImportFailureCode};
use crate::http;
use crate::save::segment;
use crate::types::SpotifyLibrary;

use super::spotify::SpotifyRef;
use super::spotify_parse::{has_next, items_of, playlist_info, to_track, total_of, wrapped_track};
use super::{Cancel, ExtList, ExtTrack, OnRead};

pub use super::spotify_parse::clean_token;

const LIKES_PAGE: usize = 50;
const PLAYLIST_PAGE: usize = 50;
const PLAYLIST_TRACKS_PAGE: usize = 100;
const ALBUM_TRACKS_PAGE: usize = 50;
const MAX_PAGES: usize = 200;
const API_ATTEMPTS: u32 = 3;

pub(crate) struct SpotifyApi<'a> {
    pub net: &'a Net,
    pub base: &'a str,
    pub retry_pause: Duration,
    pub token: &'a str,
    pub cancel: &'a Cancel,
}

impl SpotifyApi<'_> {
    async fn get(&self, path: &str) -> Result<Value, Failure> {
        let base = self.base.trim_end_matches('/');
        let url = format!("{base}{path}");
        let mut attempt = 0;
        loop {
            if self.cancel.load(Ordering::Relaxed) {
                return Err(Failure::unavailable("cancelled"));
            }
            let headers = vec![
                (
                    "Authorization".to_string(),
                    format!("Bearer {}", self.token),
                ),
                ("Accept".to_string(), "application/json".to_string()),
            ];
            let reply = http::get(self.net, url.clone(), headers, self.cancel).await;
            let retryable = match reply {
                Ok(resp) if (200..300).contains(&resp.status) => {
                    return resp.json().map_err(|error| {
                        Failure::new(ImportFailureCode::SourceUnparsed, error.to_string())
                    });
                }
                Ok(resp) if resp.status == 401 => {
                    return Err(Failure::token_invalid(401, "spotify token invalid"));
                }
                Ok(resp) if resp.status == 403 => {
                    return Err(Failure::token_invalid(403, "spotify access denied"));
                }
                Ok(resp) if resp.status == 404 => {
                    return Err(Failure::with_status(
                        ImportFailureCode::SourceNotFound,
                        404,
                        "HTTP 404",
                    ));
                }
                Ok(resp) if resp.status == 429 || resp.status >= 500 => Failure::with_status(
                    ImportFailureCode::SourceUnavailable,
                    resp.status,
                    format!("HTTP {}", resp.status),
                ),
                Ok(resp) => {
                    return Err(Failure::with_status(
                        ImportFailureCode::SourceUnavailable,
                        resp.status,
                        format!("HTTP {}", resp.status),
                    ));
                }
                Err(error) => Failure::unavailable(error),
            };
            attempt += 1;
            if attempt >= API_ATTEMPTS || self.cancel.load(Ordering::Relaxed) {
                return Err(retryable);
            }
            let pause = self.retry_pause * attempt;
            if !pause.is_zero() {
                tokio::time::sleep(pause).await;
            }
        }
    }

    pub async fn library(&self) -> Result<SpotifyLibrary, Failure> {
        let me = self.get("/me").await?;
        let owner = me["id"]
            .as_str()
            .map(str::trim)
            .filter(|id| !id.is_empty())
            .ok_or_else(|| Failure::token_invalid(401, "spotify profile has no id"))?
            .to_string();
        let display_name = me["display_name"]
            .as_str()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_string);
        let mut playlists = Vec::new();
        let mut offset = 0usize;
        for _ in 0..MAX_PAGES {
            if self.cancel.load(Ordering::Relaxed) {
                return Err(Failure::unavailable("cancelled"));
            }
            let page = self
                .get(&format!(
                    "/me/playlists?limit={PLAYLIST_PAGE}&offset={offset}"
                ))
                .await?;
            let items = items_of(&page);
            if items.is_empty() {
                break;
            }
            playlists.extend(items.iter().filter_map(playlist_info));
            offset += items.len();
            if !has_next(&page) {
                break;
            }
        }
        Ok(SpotifyLibrary {
            owner,
            display_name,
            playlists,
        })
    }

    pub async fn likes(&self, on_read: OnRead<'_>) -> Result<ExtList, Failure> {
        let tracks = self
            .collect_tracks("/me/tracks", LIKES_PAGE, None, wrapped_track, on_read)
            .await?;
        Ok(ExtList {
            title: String::new(),
            tracks,
            partial: false,
        })
    }

    pub async fn playlist(&self, id: &str, on_read: OnRead<'_>) -> Result<ExtList, Failure> {
        let encoded = segment(id);
        let meta = self.get(&format!("/playlists/{encoded}")).await?;
        let title = meta["name"].as_str().unwrap_or("").trim().to_string();
        let tracks = self
            .collect_tracks(
                &format!("/playlists/{encoded}/tracks"),
                PLAYLIST_TRACKS_PAGE,
                meta.get("tracks"),
                wrapped_track,
                on_read,
            )
            .await?;
        Ok(ExtList {
            title,
            tracks,
            partial: false,
        })
    }

    pub async fn album(&self, id: &str, on_read: OnRead<'_>) -> Result<ExtList, Failure> {
        let encoded = segment(id);
        let meta = self.get(&format!("/albums/{encoded}")).await?;
        let title = meta["name"].as_str().unwrap_or("").trim().to_string();
        let tracks = self
            .collect_tracks(
                &format!("/albums/{encoded}/tracks"),
                ALBUM_TRACKS_PAGE,
                meta.get("tracks"),
                to_track,
                on_read,
            )
            .await?;
        Ok(ExtList {
            title,
            tracks,
            partial: false,
        })
    }

    pub async fn track(&self, id: &str) -> Result<ExtList, Failure> {
        let item = self.get(&format!("/tracks/{}", segment(id))).await?;
        let Some(track) = to_track(&item) else {
            return Err(Failure::new(ImportFailureCode::SourceEmpty, "no tracks"));
        };
        Ok(ExtList {
            title: track.label(),
            tracks: vec![track],
            partial: false,
        })
    }

    pub async fn fetch(
        &self,
        source: &SpotifyRef,
        on_read: OnRead<'_>,
    ) -> Result<ExtList, Failure> {
        match source.kind {
            "playlist" => self.playlist(&source.id, on_read).await,
            "album" => self.album(&source.id, on_read).await,
            "track" => self.track(&source.id).await,
            _ => Err(Failure::new(ImportFailureCode::BadLink, source.id.clone())),
        }
    }

    async fn collect_tracks(
        &self,
        path: &str,
        page_size: usize,
        embedded: Option<&Value>,
        extract: fn(&Value) -> Option<ExtTrack>,
        on_read: OnRead<'_>,
    ) -> Result<Vec<ExtTrack>, Failure> {
        let mut tracks = Vec::new();
        let mut offset = 0usize;
        let mut more = true;
        if let Some(first) = embedded.filter(|page| page["items"].is_array()) {
            let items = items_of(first);
            let total = total_of(first);
            if !items.is_empty() || total == 0 {
                tracks.extend(items.iter().filter_map(extract));
                offset = items.len();
                on_read(tracks.len(), total.max(tracks.len()));
                more = !items.is_empty() && has_next(first);
            }
        }
        if more {
            for _ in 0..MAX_PAGES {
                if self.cancel.load(Ordering::Relaxed) {
                    break;
                }
                let page = self
                    .get(&format!("{path}?limit={page_size}&offset={offset}"))
                    .await?;
                let items = items_of(&page);
                if items.is_empty() {
                    break;
                }
                tracks.extend(items.iter().filter_map(extract));
                offset += items.len();
                on_read(tracks.len(), total_of(&page).max(tracks.len()));
                if !has_next(&page) {
                    break;
                }
            }
        }
        if tracks.is_empty() && !self.cancel.load(Ordering::Relaxed) {
            return Err(Failure::new(ImportFailureCode::SourceEmpty, "no tracks"));
        }
        Ok(tracks)
    }
}

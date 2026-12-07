use std::time::Duration;

use sc_app::Store;
use sc_chat::embeds::validate;
use sc_chat::{ConvId, Embed, EmbedKind, EmbedTrack};
use sc_library::{Library, ListKey, PLAYLIST_FAMILY, TRACK_FAMILY, USER_FAMILY};
use serde_json::Value;

use crate::chat::Chat;
use crate::compose::ChatLink;

const RESOLVE_LIMIT: Duration = Duration::from_secs(8);
const KNOWN_MAX: usize = 256;
const TRACKS_MAX: usize = 5;

impl Chat {
    pub(crate) fn resolve_links(&self, conv: ConvId) {
        let Some(library) = self.0.library.clone() else {
            return;
        };
        let (wanted, changed) = {
            let mut guard = self.state();
            let state = &mut *guard;
            let Some(thread) = state.threads.get_mut(&conv) else {
                return;
            };
            let mut changed = false;
            let mut wanted = Vec::new();
            for link in &mut thread.compose.links {
                match state.embeds.get(&link.url) {
                    Some(Some(embed)) => {
                        if link.embed.is_none() || link.loading {
                            link.urn = Some(embed.urn.clone());
                            link.embed = Some(embed.clone());
                            link.loading = false;
                            changed = true;
                        }
                    }
                    Some(None) => {
                        if link.loading {
                            link.loading = false;
                            changed = true;
                        }
                    }
                    None => {
                        if !link.loading {
                            link.loading = true;
                            changed = true;
                        }
                        wanted.push(link.clone());
                    }
                }
            }
            if state.embeds.len() + wanted.len() > KNOWN_MAX {
                state.embeds.clear();
            }
            for link in &wanted {
                state.embeds.insert(link.url.clone(), None);
            }
            (wanted, changed)
        };
        if changed {
            self.publish_compose(conv);
        }
        for link in wanted {
            let weak = self.weak();
            let library = library.clone();
            let store = self.0.store.clone();
            self.0.handle.spawn(async move {
                let embed = embed_of(&library, &store, &link).await;
                let Some(inner) = weak.upgrade() else {
                    return;
                };
                let chat = Chat(inner);
                chat.state().embeds.insert(link.url.clone(), embed);
                chat.resolve_links(conv);
            });
        }
    }
}

async fn embed_of(library: &Library, store: &Store, link: &ChatLink) -> Option<Embed> {
    let urn = match &link.urn {
        Some(urn) => urn.clone(),
        None => library.resolve(&link.url).await?,
    };
    let (key, family) = match urn.split(':').nth(1)? {
        "tracks" => (ListKey::Track { urn: urn.clone() }, TRACK_FAMILY),
        "playlists" => (ListKey::Playlist { urn: urn.clone() }, PLAYLIST_FAMILY),
        "users" => (ListKey::User { urn: urn.clone() }, USER_FAMILY),
        _ => return None,
    };
    let entity = format!("{family}{urn}");
    let mut changes = store.bus().subscribe();
    library.open(key.clone());
    let found = tokio::time::timeout(RESOLVE_LIMIT, async {
        loop {
            if let Some(found) = store.get(&entity) {
                return Some((*found.value).clone());
            }
            if changes.recv().await.is_err() && store.get(&entity).is_none() {
                return None;
            }
        }
    })
    .await
    .ok()
    .flatten();
    library.close(&key.normal());
    let value = found?;
    let embed = match family {
        TRACK_FAMILY => track_embed(&value, &urn, link),
        PLAYLIST_FAMILY => playlist_embed(&value, &urn, link),
        _ => user_embed(&value, &urn),
    };
    validate(&embed).ok()
}

fn text(value: &Value, key: &str) -> Option<String> {
    value[key]
        .as_str()
        .map(str::to_owned)
        .filter(|text| !text.is_empty())
}

fn millis(value: &Value) -> Option<u64> {
    value["full_duration"]
        .as_u64()
        .filter(|ms| *ms > 0)
        .or_else(|| value["duration"].as_u64())
}

fn bare(kind: EmbedKind, urn: &str, value: &Value) -> Embed {
    Embed {
        kind,
        urn: urn.to_owned(),
        permalink: text(value, "permalink_url").unwrap_or_default(),
        secret_token: None,
        title: text(value, "title").unwrap_or_default(),
        artist: text(&value["user"], "username"),
        artwork_url: text(value, "artwork_url"),
        duration_ms: millis(value),
        access: None,
        at_ms: None,
        tracks: Vec::new(),
        room: None,
    }
}

fn track_embed(value: &Value, urn: &str, link: &ChatLink) -> Embed {
    Embed {
        secret_token: secret_of(&link.url),
        access: text(value, "access"),
        at_ms: at_of(&link.url),
        ..bare(EmbedKind::Track, urn, value)
    }
}

fn playlist_embed(value: &Value, urn: &str, link: &ChatLink) -> Embed {
    let tracks: Vec<EmbedTrack> = value["tracks"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|track| {
            Some(EmbedTrack {
                urn: text(track, "urn")?,
                title: text(track, "title")?,
                artist: text(&track["user"], "username").unwrap_or_default(),
                duration_ms: millis(track).unwrap_or(0),
                artwork_url: text(track, "artwork_url"),
            })
        })
        .take(TRACKS_MAX)
        .collect();
    let mut embed = bare(EmbedKind::Playlist, urn, value);
    embed.artwork_url = embed
        .artwork_url
        .or_else(|| tracks.iter().find_map(|track| track.artwork_url.clone()));
    Embed {
        secret_token: secret_of(&link.url),
        tracks,
        ..embed
    }
}

fn user_embed(value: &Value, urn: &str) -> Embed {
    let name = text(value, "username").unwrap_or_default();
    Embed {
        title: name.clone(),
        artist: text(value, "full_name").filter(|full| *full != name),
        artwork_url: text(value, "avatar_url"),
        duration_ms: None,
        ..bare(EmbedKind::User, urn, value)
    }
}

fn valid_secret(token: &str) -> bool {
    token.len() > 2
        && token.starts_with("s-")
        && token[2..].bytes().all(|byte| byte.is_ascii_alphanumeric())
}

pub(crate) fn secret_of(url: &str) -> Option<String> {
    if let Some((_, query)) = url.split_once('?') {
        let query = query.split('#').next().unwrap_or(query);
        for pair in query.split('&') {
            if let Some(val) = pair.strip_prefix("secret_token=")
                && valid_secret(val)
            {
                return Some(val.to_owned());
            }
        }
    }
    let path = url.split(['?', '#']).next()?;
    let parts: Vec<&str> = path.split('/').collect();
    let host = parts
        .iter()
        .position(|part| part.ends_with("soundcloud.com"))?;
    parts
        .iter()
        .skip(host + 3)
        .find(|part| valid_secret(part))
        .map(|part| (*part).to_owned())
}

fn parse_time_raw(raw: &str) -> Option<u64> {
    let seconds = match raw.contains(':') {
        true => raw.split(':').try_fold(0u64, |total, part| {
            part.parse::<u64>().ok().map(|n| total * 60 + n)
        })?,
        false => {
            let (mut total, mut digits) = (0u64, String::new());
            for c in raw.chars() {
                match c {
                    '0'..='9' => digits.push(c),
                    'h' | 'm' | 's' => {
                        let n: u64 = digits.parse().ok()?;
                        total += n * match c {
                            'h' => 3_600,
                            'm' => 60,
                            _ => 1,
                        };
                        digits.clear();
                    }
                    _ => return None,
                }
            }
            total + digits.parse::<u64>().unwrap_or(0)
        }
    };
    (seconds > 0).then_some(seconds * 1_000)
}

pub(crate) fn at_of(url: &str) -> Option<u64> {
    if let Some((_, fragment)) = url.split_once('#') {
        for part in fragment.split('&') {
            if let Some(raw) = part.strip_prefix("t=")
                && let Some(ms) = parse_time_raw(raw)
            {
                return Some(ms);
            }
        }
    }
    if let Some((_, query)) = url.split_once('?') {
        let query = query.split('#').next().unwrap_or(query);
        for part in query.split('&') {
            if let Some(raw) = part.strip_prefix("t=")
                && let Some(ms) = parse_time_raw(raw)
            {
                return Some(ms);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::{at_of, secret_of};

    #[test]
    fn link_parts_are_read() {
        assert_eq!(
            secret_of("https://soundcloud.com/a/b/s-AbC12?si=1").as_deref(),
            Some("s-AbC12")
        );
        assert_eq!(
            secret_of("https://soundcloud.com/a/b?secret_token=s-XyZ99&si=1").as_deref(),
            Some("s-XyZ99")
        );
        assert_eq!(secret_of("https://soundcloud.com/a/s-x"), None);
        assert_eq!(at_of("https://soundcloud.com/a/b#t=1:23"), Some(83_000));
        assert_eq!(at_of("https://soundcloud.com/a/b?t=1m5s"), Some(65_000));
        assert_eq!(at_of("https://soundcloud.com/a/b?si=1&t=42"), Some(42_000));
        assert_eq!(at_of("https://soundcloud.com/a/b#foo&t=10"), Some(10_000));
        assert_eq!(at_of("https://soundcloud.com/a/b#t=x"), None);
    }
}

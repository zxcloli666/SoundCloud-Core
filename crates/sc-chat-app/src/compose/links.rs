use sc_chat::{EMBEDS_MAX, Embed};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::segments::is_soundcloud_url;

const HOST: &str = "soundcloud.com/";
const URN_KINDS: [&str; 3] = [
    "soundcloud:tracks:",
    "soundcloud:playlists:",
    "soundcloud:users:",
];
const TRAILING: [char; 13] = [
    ')', '.', ',', '!', '?', '»', ';', ':', ']', '}', '…', '*', '\'',
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ChatLink {
    pub url: String,
    pub urn: Option<String>,
    pub embed: Option<Embed>,
    pub loading: bool,
}

pub(crate) fn find_links(text: &str) -> Vec<ChatLink> {
    let mut found: Vec<ChatLink> = Vec::new();
    for token in text.split(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '\'')) {
        if found.len() == EMBEDS_MAX {
            break;
        }
        let Some(link) = link_in(token) else {
            continue;
        };
        if !found.iter().any(|known| known.url == link.url) {
            found.push(link);
        }
    }
    found
}

fn link_in(token: &str) -> Option<ChatLink> {
    let lower = token.to_ascii_lowercase();
    if let Some(at) = lower.find(HOST) {
        let start = start_of(&lower, at);
        let free = lower[..start]
            .chars()
            .next_back()
            .is_none_or(|c| !(c.is_alphanumeric() || matches!(c, '_' | '.' | '@' | '-')));
        if !free {
            return None;
        }
        let raw = token[start..].trim_end_matches(TRAILING);
        let normalized = normalize_url(raw);
        let normalized = unwrap_player_url(&normalized).unwrap_or(normalized);
        if !is_soundcloud_url(&normalized) {
            return None;
        }
        return Some(ChatLink {
            url: normalized,
            urn: None,
            embed: None,
            loading: false,
        });
    }
    if let Some(at) = lower.find("scd:users:scd_") {
        let prefix = "scd:users:scd_";
        let digits: String = token[at + prefix.len()..]
            .chars()
            .take_while(char::is_ascii_digit)
            .collect();
        if !digits.is_empty() {
            let urn = format!("{prefix}{digits}");
            return Some(ChatLink {
                url: urn.clone(),
                urn: Some(urn),
                embed: None,
                loading: false,
            });
        }
    }
    URN_KINDS.iter().find_map(|kind| {
        let at = lower.find(kind)?;
        let digits: String = token[at + kind.len()..]
            .chars()
            .take_while(char::is_ascii_digit)
            .collect();
        (!digits.is_empty()).then(|| {
            let urn = format!("{kind}{digits}");
            ChatLink {
                url: urn.clone(),
                urn: Some(urn),
                embed: None,
                loading: false,
            }
        })
    })
}

fn normalize_url(raw: &str) -> String {
    let lower = raw.to_ascii_lowercase();
    if lower.starts_with("https://") || lower.starts_with("http://") {
        raw.to_owned()
    } else {
        format!("https://{raw}")
    }
}

fn unwrap_player_url(url: &str) -> Option<String> {
    let lower = url.to_ascii_lowercase();
    if !lower.contains("w.soundcloud.com/player") {
        return None;
    }
    let query = url.split_once('?')?.1.split('#').next()?;
    for pair in query.split('&') {
        if let Some(value) = pair.strip_prefix("url=") {
            let decoded = percent_decode(value);
            if !decoded.is_empty() {
                return Some(normalize_url(&decoded));
            }
        }
    }
    None
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex(bytes[i + 1]), hex(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| input.to_owned())
}

fn hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn start_of(lower: &str, host: usize) -> usize {
    let head = &lower[..host];
    for scheme in ["https://", "http://"] {
        if let Some(at) = head.rfind(scheme)
            && head[at + scheme.len()..]
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.'))
        {
            return at;
        }
    }
    head.char_indices()
        .rev()
        .take_while(|(_, c)| c.is_ascii_alphanumeric() || matches!(c, '-' | '.'))
        .last()
        .map_or(host, |(at, _)| at)
}

#[cfg(test)]
mod tests {
    use super::find_links;

    #[test]
    fn finds_soundcloud_and_native_user_urns() {
        let links =
            find_links("check soundcloud:users:1053353218 and scd:users:scd_797234056932213!");
        let urns: Vec<_> = links.iter().filter_map(|l| l.urn.as_deref()).collect();
        assert_eq!(
            urns,
            vec![
                "soundcloud:users:1053353218",
                "scd:users:scd_797234056932213"
            ]
        );
    }

    #[test]
    fn ignores_native_user_urn_without_digits() {
        assert!(find_links("scd:users:scd_ scd:users:scd_abc").is_empty());
    }
}

use sc_chat::{EMBEDS_MAX, Embed};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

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
#[serde(rename_all = "camelCase")]
pub struct ChatLink {
    pub url: String,
    pub urn: Option<String>,
    pub embed: Option<Embed>,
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
        let url = token[start..].trim_end_matches(TRAILING);
        let path = url.len() > lower[start..].find(HOST)? + HOST.len();
        return (free && path).then(|| ChatLink {
            url: url.to_owned(),
            urn: None,
            embed: None,
        });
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
            }
        })
    })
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

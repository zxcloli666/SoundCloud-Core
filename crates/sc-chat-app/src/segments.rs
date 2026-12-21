use std::collections::BTreeSet;

use sc_chat::{Embed, RichText, Span, SpanKind, UserId};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

const INVITE_PREFIX: &str = "scd://invite?token=";
const INVITE_MIN: usize = 16;
const INVITE_MAX: usize = 128;
const URL_STOP: [char; 5] = ['<', '>', '"', '\'', '`'];
const URL_TRAILING: [char; 14] = [
    ')', '.', ',', '!', '?', '»', ';', ':', ']', '}', '…', '*', '\'', '"',
];
const SC_HOSTS: [&str; 7] = [
    "soundcloud.com",
    "www.soundcloud.com",
    "m.soundcloud.com",
    "on.soundcloud.com",
    "w.soundcloud.com",
    "api.soundcloud.com",
    "api-v2.soundcloud.com",
];
const SC_SKIP_FIRST: [&str; 17] = [
    "discover",
    "search",
    "you",
    "stream",
    "upload",
    "charts",
    "pages",
    "settings",
    "notifications",
    "messages",
    "terms-of-use",
    "privacy",
    "pro",
    "go",
    "jobs",
    "imprint",
    "mobile",
];

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ChatSegment {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub spoiler: bool,
    pub link: Option<String>,
    pub mention: Option<UserId>,
    pub sc_urn: Option<String>,
    pub sc_link: bool,
    pub invite_token: Option<String>,
}

pub(crate) fn segments(rich: &RichText, embeds: &[Embed]) -> Vec<ChatSegment> {
    let units: Vec<u16> = rich.text.encode_utf16().collect();
    let spans = clean_spans(rich, &units);
    let base = if spans.is_empty() {
        plain(&rich.text)
    } else {
        let mut cuts = BTreeSet::from([0, units.len()]);
        for (start, end, _) in &spans {
            cuts.insert(*start);
            cuts.insert(*end);
        }
        let bounds: Vec<usize> = cuts.into_iter().collect();
        bounds
            .windows(2)
            .map(|pair| {
                let (from, to) = (pair[0], pair[1]);
                let mut segment = ChatSegment {
                    text: String::from_utf16_lossy(&units[from..to]),
                    ..ChatSegment::default()
                };
                for (start, end, span) in &spans {
                    if *start <= from && *end >= to {
                        apply(&mut segment, span, embeds);
                    }
                }
                segment
            })
            .collect()
    };
    let mut out = Vec::with_capacity(base.len());
    for seg in base {
        if seg.code || seg.link.is_some() || seg.mention.is_some() {
            out.push(seg);
        } else {
            split_auto_links(seg, embeds, &mut out);
        }
    }
    out
}

pub(crate) fn plain(text: &str) -> Vec<ChatSegment> {
    if text.is_empty() {
        return Vec::new();
    }
    vec![ChatSegment {
        text: text.to_owned(),
        ..ChatSegment::default()
    }]
}

pub(crate) fn clean_spans<'a>(rich: &'a RichText, units: &[u16]) -> Vec<(usize, usize, &'a Span)> {
    rich.spans
        .iter()
        .map(|span| {
            let start = boundary(units, span.start as usize);
            let end = boundary(units, span.start as usize + span.len as usize);
            (start, end, span)
        })
        .filter(|(start, end, _)| end > start)
        .collect()
}

fn boundary(units: &[u16], index: usize) -> usize {
    let index = index.min(units.len());
    let low = index > 0 && index < units.len() && (0xdc00..=0xdfff).contains(&units[index]);
    if low { index + 1 } else { index }
}

fn apply(segment: &mut ChatSegment, span: &Span, embeds: &[Embed]) {
    match span.kind {
        SpanKind::Bold => segment.bold = true,
        SpanKind::Italic => segment.italic = true,
        SpanKind::Code => segment.code = true,
        SpanKind::Spoiler => segment.spoiler = true,
        SpanKind::Mention => segment.mention = span.user_id.clone(),
        SpanKind::Link => {
            if let Some(url) = span.url.as_deref().filter(|url| safe_url(url)) {
                set_link(segment, url, embeds);
            }
        }
    }
}

fn set_link(segment: &mut ChatSegment, url: &str, embeds: &[Embed]) {
    segment.link = Some(url.to_owned());
    segment.sc_link = is_soundcloud_url(url);
    let clean = strip_query_hash(url);
    segment.sc_urn = embeds
        .iter()
        .find(|embed| {
            !embed.permalink.is_empty()
                && (embed.permalink == url || strip_query_hash(&embed.permalink) == clean)
        })
        .map(|embed| embed.urn.clone());
}

fn split_auto_links(seg: ChatSegment, embeds: &[Embed], out: &mut Vec<ChatSegment>) {
    let text = seg.text.as_str();
    let lower = text.to_ascii_lowercase();
    let mut cursor = 0;
    while cursor < text.len() {
        let rest = &lower[cursor..];
        let hit = [
            rest.find("https://"),
            rest.find("http://"),
            rest.find(INVITE_PREFIX),
        ]
        .into_iter()
        .flatten()
        .min();
        let Some(rel) = hit else {
            break;
        };
        let start = cursor + rel;
        let tail = &text[start..];
        let end = start
            + tail
                .find(|c: char| c.is_whitespace() || URL_STOP.contains(&c))
                .unwrap_or(tail.len());
        let raw = text[start..end].trim_end_matches(URL_TRAILING);
        if let Some(token) = parse_invite_token(raw) {
            if start > cursor {
                out.push(clone_slice(&seg, &text[cursor..start]));
            }
            let mut piece = clone_slice(&seg, raw);
            piece.invite_token = Some(token);
            out.push(piece);
            cursor = start + raw.len();
            continue;
        }
        if safe_url(raw) {
            if start > cursor {
                out.push(clone_slice(&seg, &text[cursor..start]));
            }
            let mut piece = clone_slice(&seg, raw);
            set_link(&mut piece, raw, embeds);
            out.push(piece);
            cursor = start + raw.len();
            continue;
        }
        let next = end.max(start + 1);
        out.push(clone_slice(&seg, &text[cursor..next]));
        cursor = next;
    }
    if cursor < text.len() {
        out.push(clone_slice(&seg, &text[cursor..]));
    }
}

fn clone_slice(base: &ChatSegment, text: &str) -> ChatSegment {
    ChatSegment {
        text: text.to_owned(),
        bold: base.bold,
        italic: base.italic,
        code: base.code,
        spoiler: base.spoiler,
        link: None,
        mention: None,
        sc_urn: None,
        sc_link: false,
        invite_token: None,
    }
}

pub(crate) fn parse_invite_token(raw: &str) -> Option<String> {
    let lower = raw.to_ascii_lowercase();
    if !lower.starts_with(INVITE_PREFIX) {
        return None;
    }
    let raw_token = &raw[INVITE_PREFIX.len()..];
    let token = raw_token.split(['&', '#']).next()?;
    let valid_len = (INVITE_MIN..=INVITE_MAX).contains(&token.len());
    let valid_chars = token
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'));
    (valid_len && valid_chars).then(|| token.to_owned())
}

pub(crate) fn safe_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    let Some(rest) = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"))
    else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    !host.is_empty()
        && host.contains('.')
        && !host.starts_with('.')
        && !host.ends_with('.')
        && !url
            .chars()
            .any(|c| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '\''))
}

pub(crate) fn is_soundcloud_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    let Some(rest) = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"))
    else {
        return false;
    };
    let (host, tail) = rest.split_once('/').unwrap_or((rest, ""));
    let host = host.split(':').next().unwrap_or(host);
    if !SC_HOSTS.contains(&host) {
        return false;
    }
    let path = tail.split(['?', '#']).next().unwrap_or("");
    let first = path.split('/').find(|part| !part.is_empty());
    let Some(first) = first else {
        return false;
    };
    !SC_SKIP_FIRST.contains(&first)
}

fn strip_query_hash(url: &str) -> &str {
    url.split(['?', '#'])
        .next()
        .unwrap_or(url)
        .trim_end_matches('/')
}

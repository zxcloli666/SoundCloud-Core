use sc_chat::{RichText, Span, SpanKind, UserId};

use crate::segments::{clean_spans, safe_url};

const MARKERS: [(&str, SpanKind); 4] = [
    ("**", SpanKind::Bold),
    ("__", SpanKind::Italic),
    ("||", SpanKind::Spoiler),
    ("`", SpanKind::Code),
];
const URL_STOP: [char; 5] = ['<', '>', '"', '\'', '`'];
const URL_TRAILING: [char; 14] = [
    ')', '.', ',', '!', '?', '»', ';', ':', ']', '}', '…', '*', '\'', '"',
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MentionPick {
    pub(crate) user_id: UserId,
    pub(crate) name: String,
}

pub(crate) fn compose_rich(input: &str, picks: &[MentionPick]) -> RichText {
    let units: Vec<u16> = input.trim().encode_utf16().collect();
    let mut spans = Vec::new();
    let text = String::from_utf16_lossy(&parse_markers(&units, 0, &mut spans));
    let links = link_spans(&text, &spans);
    let mentions = mention_spans(&text, &spans, picks);
    spans.extend(links);
    spans.extend(mentions);
    spans.sort_by(|a, b| a.start.cmp(&b.start).then(b.len.cmp(&a.len)));
    RichText { text, spans }
}

fn parse_markers(input: &[u16], offset: usize, spans: &mut Vec<Span>) -> Vec<u16> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < input.len() {
        if let Some((token, kind)) = marker_at(input, at) {
            let open = at + token.len();
            if let Some(close) = find(input, &token, open)
                && close > open
                && trimmed(&input[open..close])
            {
                let start = offset + out.len();
                let inner = &input[open..close];
                let text = match kind {
                    SpanKind::Code => inner.to_vec(),
                    _ => parse_markers(inner, start, spans),
                };
                spans.push(span(kind, start, text.len(), None, None));
                out.extend(text);
                at = close + token.len();
                continue;
            }
        }
        out.push(input[at]);
        at += 1;
    }
    out
}

fn marker_at(input: &[u16], at: usize) -> Option<(Vec<u16>, SpanKind)> {
    MARKERS.iter().find_map(|(token, kind)| {
        let token: Vec<u16> = token.encode_utf16().collect();
        input[at..].starts_with(&token).then_some((token, *kind))
    })
}

fn find(input: &[u16], token: &[u16], from: usize) -> Option<usize> {
    (from..input.len()).find(|at| input[*at..].starts_with(token))
}

fn trimmed(inner: &[u16]) -> bool {
    let blank = |unit: &u16| char::from_u32(u32::from(*unit)).is_some_and(char::is_whitespace);
    !inner.first().is_some_and(blank) && !inner.last().is_some_and(blank)
}

fn span(
    kind: SpanKind,
    start: usize,
    len: usize,
    url: Option<String>,
    user: Option<UserId>,
) -> Span {
    Span {
        kind,
        start: start as u32,
        len: len as u32,
        url,
        user_id: user,
    }
}

fn utf16_at(text: &str, byte: usize) -> usize {
    text[..byte].encode_utf16().count()
}

fn inside_code(spans: &[Span], start: usize, end: usize) -> bool {
    spans.iter().any(|span| {
        span.kind == SpanKind::Code
            && (span.start as usize) < end
            && (span.start + span.len) as usize > start
    })
}

fn find_urls(text: &str) -> Vec<(usize, usize)> {
    let lower = text.to_ascii_lowercase();
    let mut found = Vec::new();
    let mut at = 0;
    while at < text.len() {
        let rest = &lower[at..];
        let Some(hit) = [rest.find("http://"), rest.find("https://")]
            .into_iter()
            .flatten()
            .min()
        else {
            break;
        };
        let start = at + hit;
        let tail = &text[start..];
        let end = start
            + tail
                .find(|c: char| c.is_whitespace() || URL_STOP.contains(&c))
                .unwrap_or(tail.len());
        let raw = text[start..end].trim_end_matches(URL_TRAILING);
        if safe_url(raw) {
            found.push((start, start + raw.len()));
        }
        at = end.max(start + 1);
    }
    found
}

fn link_spans(text: &str, spans: &[Span]) -> Vec<Span> {
    find_urls(text)
        .into_iter()
        .filter_map(|(from, to)| {
            let start = utf16_at(text, from);
            let end = utf16_at(text, to);
            let url = text[from..to].to_owned();
            (!inside_code(spans, start, end))
                .then(|| span(SpanKind::Link, start, end - start, Some(url), None))
        })
        .collect()
}

fn mention_spans(text: &str, spans: &[Span], picks: &[MentionPick]) -> Vec<Span> {
    let mut found = Vec::new();
    for pick in picks {
        let token = format!("@{}", pick.name);
        let mut from = 0;
        while let Some(hit) = text[from..].find(&token) {
            let at = from + hit;
            let end = at + token.len();
            let start16 = utf16_at(text, at);
            let end16 = utf16_at(text, end);
            let name_end = text[end..]
                .chars()
                .next()
                .is_none_or(|next| !(next.is_alphanumeric() || next == '_'));
            if name_end && !inside_code(spans, start16, end16) {
                found.push(span(
                    SpanKind::Mention,
                    start16,
                    end16 - start16,
                    None,
                    Some(pick.user_id.clone()),
                ));
            }
            from = end;
        }
    }
    found
}

pub(crate) fn composer_text(rich: &RichText) -> String {
    let units: Vec<u16> = rich.text.encode_utf16().collect();
    let marked: Vec<(usize, usize, &str)> = clean_spans(rich, &units)
        .into_iter()
        .filter_map(|(start, end, span)| token_of(span.kind).map(|token| (start, end, token)))
        .collect();
    if marked.is_empty() {
        return rich.text.clone();
    }
    let mut out: Vec<u16> = Vec::with_capacity(units.len() + marked.len() * 4);
    for at in 0..=units.len() {
        let mut closing: Vec<&(usize, usize, &str)> =
            marked.iter().filter(|(_, end, _)| *end == at).collect();
        closing.sort_by_key(|span| std::cmp::Reverse(span.0));
        let mut opening: Vec<&(usize, usize, &str)> =
            marked.iter().filter(|(start, _, _)| *start == at).collect();
        opening.sort_by_key(|span| std::cmp::Reverse(span.1 - span.0));
        for (_, _, token) in closing.into_iter().chain(opening) {
            out.extend(token.encode_utf16());
        }
        if let Some(unit) = units.get(at) {
            out.push(*unit);
        }
    }
    String::from_utf16_lossy(&out)
}

fn token_of(kind: SpanKind) -> Option<&'static str> {
    MARKERS
        .iter()
        .find(|(_, marker)| *marker == kind)
        .map(|(token, _)| *token)
}

pub(crate) fn mention_picks(rich: &RichText) -> Vec<MentionPick> {
    let units: Vec<u16> = rich.text.encode_utf16().collect();
    rich.spans
        .iter()
        .filter(|span| span.kind == SpanKind::Mention)
        .filter_map(|span| {
            let start = (span.start as usize + 1).min(units.len());
            let end = ((span.start + span.len) as usize).min(units.len());
            Some(MentionPick {
                user_id: span.user_id.clone()?,
                name: String::from_utf16_lossy(&units[start..end.max(start)]),
            })
        })
        .collect()
}

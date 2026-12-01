use std::collections::BTreeSet;

use sc_chat::{Embed, RichText, Span, SpanKind, UserId};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ChatSegment {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub spoiler: bool,
    pub link: Option<String>,
    pub mention: Option<UserId>,
    pub sc_urn: Option<String>,
}

pub(crate) fn segments(rich: &RichText, embeds: &[Embed]) -> Vec<ChatSegment> {
    let units: Vec<u16> = rich.text.encode_utf16().collect();
    let spans = clean_spans(rich, &units);
    if spans.is_empty() {
        return plain(&rich.text);
    }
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
            segment.link = span
                .url
                .as_deref()
                .filter(|url| safe_url(url))
                .map(str::to_owned);
            segment.sc_urn = segment.link.as_ref().and_then(|url| {
                embeds
                    .iter()
                    .find(|embed| embed.permalink == *url)
                    .map(|embed| embed.urn.clone())
            });
        }
    }
}

pub(crate) fn safe_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    let rest = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"));
    rest.is_some_and(|rest| !rest.is_empty() && !rest.contains(char::is_whitespace))
}

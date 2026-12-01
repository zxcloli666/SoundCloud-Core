use crate::stamp::stamp;

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Parsed {
    pub time: f64,
    pub text: String,
    pub words: Option<Words>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Words {
    pub stamps: Vec<Stamp>,
    pub end: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Stamp {
    pub time: f64,
    pub at: usize,
}

pub(crate) fn parse_lrc(lrc: &str) -> Vec<Parsed> {
    let offset = offset_tag(lrc) / 1000.0;
    let mut lines = Vec::new();
    for raw in lrc.split('\n') {
        let mut rest = raw.trim();
        let mut times = Vec::new();
        while let Some((time, used)) = stamp(rest, b'[', b']', false) {
            times.push(time);
            rest = rest[used..].trim_start();
        }
        let (text, words) = word_tags(rest, offset);
        let single = times.len() == 1;
        for time in times {
            lines.push(Parsed {
                time: (time - offset).max(0.0),
                text: text.clone(),
                words: if single { words.clone() } else { None },
            });
        }
    }
    lines.sort_by(|a, b| a.time.total_cmp(&b.time));
    lines
}

fn offset_tag(lrc: &str) -> f64 {
    lrc.split('\n').find_map(offset_of).unwrap_or(0.0)
}

fn offset_of(line: &str) -> Option<f64> {
    let line = line.trim_start();
    let head = line.get(..8)?;
    if !head.eq_ignore_ascii_case("[offset:") {
        return None;
    }
    let rest = line[8..].trim_start();
    let sign = usize::from(rest.starts_with(['+', '-']));
    let digits = rest[sign..].bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 {
        return None;
    }
    let (number, tail) = rest.split_at(sign + digits);
    if !tail.trim_start().starts_with(']') {
        return None;
    }
    number.parse().ok()
}

fn word_tags(rest: &str, offset: f64) -> (String, Option<Words>) {
    let bytes = rest.as_bytes();
    let mut stamps = Vec::new();
    let mut plain = String::new();
    let mut chars = 0;
    let mut last = 0;
    let mut at = 0;
    while at < bytes.len() {
        let found = if bytes[at] == b'<' {
            stamp(&rest[at..], b'<', b'>', false)
        } else {
            None
        };
        let Some((time, used)) = found else {
            at += 1;
            continue;
        };
        plain.push_str(&rest[last..at]);
        chars += rest[last..at].chars().count();
        stamps.push(Stamp {
            time: (time - offset).max(0.0),
            at: chars,
        });
        at += used;
        last = at;
    }
    plain.push_str(&rest[last..]);
    let text = plain.trim().to_owned();
    if stamps.len() < 2 {
        return (text, None);
    }
    let lead = plain.chars().count() - plain.trim_start().chars().count();
    for stamp in &mut stamps {
        stamp.at = stamp.at.saturating_sub(lead);
    }
    let length = text.chars().count();
    let end = stamps[stamps.len() - 1];
    if end.at < length || !in_sequence(&stamps, length) {
        return (text, None);
    }
    stamps.pop();
    (
        text,
        Some(Words {
            stamps,
            end: end.time,
        }),
    )
}

fn in_sequence(stamps: &[Stamp], length: usize) -> bool {
    stamps.iter().enumerate().all(|(index, stamp)| {
        stamp.at <= length
            && (index == 0
                || (stamp.time >= stamps[index - 1].time && stamp.at > stamps[index - 1].at))
    })
}

pub(crate) fn has_text(lines: &[Parsed]) -> bool {
    lines.iter().any(|line| !line.text.is_empty())
}

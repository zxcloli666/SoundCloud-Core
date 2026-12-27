use crate::own_words::{
    canonicalize_enhanced_lrc, has_word_or_clock_tag, parse_bracket_stamp, validate_enhanced_rows,
};
use crate::stamp::stamp;
use crate::view::{OwnCheck, OwnKind};
use crate::yaml;

pub const MAX_BYTES: usize = 64 * 1024;
pub const MAX_WORDS_BYTES: usize = 128 * 1024;

pub(crate) fn normalize(text: &str) -> String {
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .trim()
        .to_owned()
}

pub fn strip_word_tags(words: &str) -> String {
    let mut out = String::with_capacity(words.len());
    let mut rest = words;
    while let Some(open) = rest.find('<') {
        out.push_str(&rest[..open]);
        let tail = &rest[open..];
        match parse_bracket_stamp(tail, b'<', b'>') {
            Some((_, used)) => rest = &tail[used..],
            None => {
                out.push('<');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn after_time_tags(line: &str) -> Option<&str> {
    stamp(line, b'[', b']', true)?;
    let mut rest = line;
    while let Some((_, used)) = stamp(rest, b'[', b']', true) {
        rest = rest[used..].trim_start();
    }
    Some(rest)
}

fn is_meta(row: &str) -> bool {
    let Some(inner) = row.strip_prefix('[').and_then(|row| row.strip_suffix(']')) else {
        return false;
    };
    let Some((name, _)) = inner.split_once(':') else {
        return false;
    };
    !name.is_empty() && name.chars().all(|ch| ch.is_ascii_alphabetic() || ch == '#')
}

fn leading_lines(raw: &str) -> usize {
    let raw = raw.replace("\r\n", "\n").replace('\r', "\n");
    let lead: String = raw.chars().take_while(|ch| ch.is_whitespace()).collect();
    lead.split('\n').count()
}

pub(crate) fn check(raw: &str) -> OwnCheck {
    let text = normalize(raw);
    if text.is_empty() {
        return verdict(OwnKind::Empty, 0, None, false, false);
    }
    if text.contains('\0') {
        let bad = text
            .split('\n')
            .position(|row| row.contains('\0'))
            .unwrap_or(0);
        return verdict(
            OwnKind::Plain,
            0,
            Some(bad + leading_lines(raw)),
            false,
            false,
        );
    }
    if yaml::looks_like_yaml(&text) {
        return check_yaml(raw, &text);
    }
    let rows: Vec<&str> = text.split('\n').map(str::trim).collect();
    let lines = rows
        .iter()
        .filter(|row| !row.is_empty() && !is_meta(row))
        .count();
    if !rows.iter().any(|row| after_time_tags(row).is_some()) {
        return verdict(OwnKind::Plain, lines, None, false, text.len() > MAX_BYTES);
    }
    let any_words = rows
        .iter()
        .any(|row| after_time_tags(row).is_some_and(has_word_or_clock_tag));
    let bad = if any_words {
        validate_enhanced_rows(&rows, is_meta)
    } else {
        rows.iter()
            .position(|row| !row.is_empty() && !is_meta(row) && after_time_tags(row).is_none())
    };
    let sung = rows.iter().any(|row| {
        after_time_tags(row).is_some_and(|rest| !strip_word_tags(rest).trim().is_empty())
    });
    let too_long = if any_words {
        let canonical = canonicalize_enhanced_lrc(&text, is_meta);
        canonical.len() > MAX_WORDS_BYTES || strip_word_tags(&canonical).len() > MAX_BYTES
    } else {
        text.len() > MAX_BYTES
    };
    let bad_line = bad.map(|row| row + leading_lines(raw));
    verdict(OwnKind::Synced, lines, bad_line, !sung, too_long)
}

fn check_yaml(raw: &str, text: &str) -> OwnCheck {
    if text.len() > MAX_WORDS_BYTES {
        return verdict(OwnKind::Synced, 0, None, false, true);
    }
    match yaml::render(text) {
        Ok(rendered) => {
            let too_long = rendered.synced_lrc.len() > MAX_BYTES
                || rendered
                    .synced_words
                    .as_ref()
                    .is_some_and(|words| words.len() > MAX_WORDS_BYTES);
            verdict(OwnKind::Synced, rendered.lines, None, false, too_long)
        }
        Err(err) => verdict(
            OwnKind::Synced,
            0,
            Some(err.line + leading_lines(raw)),
            false,
            false,
        ),
    }
}

fn verdict(
    kind: OwnKind,
    lines: usize,
    bad_line: Option<usize>,
    silent: bool,
    too_long: bool,
) -> OwnCheck {
    OwnCheck {
        kind,
        lines,
        bad_line,
        silent,
        too_long,
        can_save: kind != OwnKind::Empty && bad_line.is_none() && !silent && !too_long,
    }
}

pub(crate) fn input_of(raw: &str, check: &OwnCheck) -> crate::own::OwnInput {
    let text = normalize(raw);
    if check.kind != OwnKind::Synced {
        return crate::own::OwnInput {
            plain_text: Some(text),
            ..Default::default()
        };
    }
    if yaml::looks_like_yaml(&text)
        && let Ok(rendered) = yaml::render(&text)
    {
        return crate::own::OwnInput {
            synced_lrc: Some(rendered.synced_lrc),
            synced_words: rendered.synced_words,
            ..Default::default()
        };
    }
    if has_word_or_clock_tag(&text) {
        let canonical = canonicalize_enhanced_lrc(&text, is_meta);
        let stripped = strip_word_tags(&canonical);
        return crate::own::OwnInput {
            synced_lrc: Some(stripped),
            synced_words: Some(canonical),
            ..Default::default()
        };
    }
    crate::own::OwnInput {
        synced_lrc: Some(text),
        ..Default::default()
    }
}

pub(crate) fn preview(lrc: Option<&str>, plain: Option<&str>, count: usize) -> Vec<String> {
    let rows: Vec<String> = match lrc {
        Some(lrc) => lrc
            .split('\n')
            .map(|line| strip_word_tags(after_time_tags(line.trim()).unwrap_or("")))
            .collect(),
        None => plain.unwrap_or("").split('\n').map(str::to_owned).collect(),
    };
    rows.into_iter()
        .map(|row| row.trim().to_owned())
        .filter(|row| !row.is_empty())
        .take(count)
        .collect()
}

pub(crate) fn length_label(seconds: Option<f64>) -> String {
    match seconds {
        Some(seconds) if seconds.is_finite() && seconds > 0.0 => {
            let whole = seconds.round() as u64;
            format!("{}:{:02}", whole / 60, whole % 60)
        }
        _ => String::new(),
    }
}

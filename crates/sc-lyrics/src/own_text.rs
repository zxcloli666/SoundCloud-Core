use crate::stamp::stamp;
use crate::view::{OwnCheck, OwnKind};

pub const MAX_BYTES: usize = 64 * 1024;

pub(crate) fn normalize(text: &str) -> String {
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .trim()
        .to_owned()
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
    let too_long = text.len() > MAX_BYTES;
    if text.is_empty() {
        return verdict(OwnKind::Empty, 0, None, false, false);
    }
    let rows: Vec<&str> = text.split('\n').map(str::trim).collect();
    let words = rows
        .iter()
        .filter(|row| !row.is_empty() && !is_meta(row))
        .count();
    if !rows.iter().any(|row| after_time_tags(row).is_some()) {
        return verdict(OwnKind::Plain, words, None, false, too_long);
    }
    let bad = rows
        .iter()
        .position(|row| !row.is_empty() && !is_meta(row) && after_time_tags(row).is_none());
    let sung = rows
        .iter()
        .any(|row| after_time_tags(row).is_some_and(|rest| !rest.trim().is_empty()));
    let bad_line = bad.map(|row| row + leading_lines(raw));
    verdict(OwnKind::Synced, words, bad_line, !sung, too_long)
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
    if check.kind == OwnKind::Synced {
        crate::own::OwnInput {
            synced_lrc: Some(text),
            ..Default::default()
        }
    } else {
        crate::own::OwnInput {
            plain_text: Some(text),
            ..Default::default()
        }
    }
}

pub(crate) fn preview(lrc: Option<&str>, plain: Option<&str>, count: usize) -> Vec<String> {
    let rows: Vec<String> = match lrc {
        Some(lrc) => lrc
            .split('\n')
            .map(|line| after_time_tags(line.trim()).unwrap_or("").to_owned())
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

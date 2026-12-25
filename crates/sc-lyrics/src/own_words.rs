pub(crate) fn parse_line_stamps(line: &str) -> Option<(Vec<i64>, usize)> {
    let (first_ms, mut used) = parse_bracket_stamp(line, b'[', b']')?;
    let mut stamps = vec![first_ms];
    loop {
        let trimmed = line[used..].trim_start();
        let ws = line[used..].len() - trimmed.len();
        let Some((ms, next_used)) = parse_bracket_stamp(trimmed, b'[', b']') else {
            break;
        };
        stamps.push(ms);
        used += ws + next_used;
    }
    Some((stamps, used))
}

pub(crate) fn parse_bracket_stamp(text: &str, open: u8, close: u8) -> Option<(i64, usize)> {
    let bytes = text.as_bytes();
    if bytes.first() != Some(&open) {
        return None;
    }
    let body = &text[1..];
    let end = body.find(close as char)?;
    let tag = &body[..end];
    let (minutes, rest) = tag.split_once(':')?;
    let (seconds, fraction) = match rest.split_once(['.', ':']) {
        Some((secs, frac)) => (secs, Some(frac)),
        None => (rest, None),
    };
    if !is_digits(minutes, 1, 3) || !is_digits(seconds, 2, 2) || seconds >= "60" {
        return None;
    }
    let frac_ms = match fraction {
        None => 0,
        Some(frac) if is_digits(frac, 1, 3) => {
            let value: i64 = frac.parse().ok()?;
            match frac.len() {
                1 => value * 100,
                2 => value * 10,
                _ => value,
            }
        }
        Some(_) => return None,
    };
    let mins: i64 = minutes.parse().ok()?;
    let secs: i64 = seconds.parse().ok()?;
    Some((mins * 60_000 + secs * 1_000 + frac_ms, end + 2))
}

pub(crate) fn looks_like_clock_tag(tail: &str) -> bool {
    let Some(inner) = tail.strip_prefix('<').and_then(|s| s.split('>').next()) else {
        return false;
    };
    if inner.len() == tail.len().saturating_sub(1) || inner.len() > 16 {
        return false;
    }
    inner.contains(':')
        && inner
            .bytes()
            .all(|byte| byte.is_ascii_digit() || matches!(byte, b':' | b'.'))
}

pub(crate) fn has_word_or_clock_tag(text: &str) -> bool {
    let mut rest = text;
    while let Some(open) = rest.find('<') {
        let tail = &rest[open..];
        if parse_bracket_stamp(tail, b'<', b'>').is_some() || looks_like_clock_tag(tail) {
            return true;
        }
        rest = &tail[1..];
    }
    false
}

pub(crate) fn validate_enhanced_rows(rows: &[&str], is_meta: fn(&str) -> bool) -> Option<usize> {
    let mut prev_line_ms: Option<i64> = None;
    let mut has_words = false;
    for (idx, &row) in rows.iter().enumerate() {
        if row.is_empty() || is_meta(row) {
            continue;
        }
        let Some((stamps, prefix_len)) = parse_line_stamps(row) else {
            return Some(idx);
        };
        for &stamp_ms in &stamps {
            if prev_line_ms.is_some_and(|prev| stamp_ms < prev) {
                return Some(idx);
            }
            prev_line_ms = Some(stamp_ms);
        }
        let body = &row[prefix_len..];
        let Ok((plain_body, word_stamps)) = scan_word_tags(body) else {
            return Some(idx);
        };
        if !word_stamps.is_empty() {
            if stamps.len() != 1 || !validate_line_word_stamps(stamps[0], &plain_body, &word_stamps)
            {
                return Some(idx);
            }
            has_words = true;
        }
    }
    if !has_words {
        return Some(0);
    }
    None
}

pub(crate) fn canonicalize_enhanced_lrc(text: &str, is_meta: fn(&str) -> bool) -> String {
    text.split('\n')
        .map(|raw| canonicalize_line(raw.trim(), is_meta))
        .collect::<Vec<_>>()
        .join("\n")
}

fn canonicalize_line(row: &str, is_meta: fn(&str) -> bool) -> String {
    if row.is_empty() || is_meta(row) {
        return row.to_owned();
    }
    let Some((stamps, prefix_len)) = parse_line_stamps(row) else {
        return row.to_owned();
    };
    let mut out = String::with_capacity(row.len() + 8);
    for ms in stamps {
        out.push('[');
        out.push_str(&format_centis(ms));
        out.push(']');
    }
    let mut rest = &row[prefix_len..];
    while let Some(open) = rest.find('<') {
        out.push_str(&rest[..open]);
        let tail = &rest[open..];
        match parse_bracket_stamp(tail, b'<', b'>') {
            Some((ms, used)) => {
                out.push('<');
                out.push_str(&format_centis(ms));
                out.push('>');
                rest = &tail[used..];
            }
            None => {
                out.push('<');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn scan_word_tags(body: &str) -> Result<(String, Vec<(i64, usize)>), ()> {
    let mut plain = String::with_capacity(body.len());
    let mut stamps = Vec::new();
    let mut chars = 0usize;
    let mut cursor = 0usize;
    let bytes = body.as_bytes();
    while cursor < bytes.len() {
        if bytes[cursor] == b'<' {
            if let Some((ms, used)) = parse_bracket_stamp(&body[cursor..], b'<', b'>') {
                stamps.push((ms, chars));
                cursor += used;
                continue;
            }
            if looks_like_clock_tag(&body[cursor..]) {
                return Err(());
            }
        }
        let ch = body[cursor..].chars().next().unwrap_or_default();
        plain.push(ch);
        chars += 1;
        cursor += ch.len_utf8();
    }
    Ok((plain, stamps))
}

fn validate_line_word_stamps(
    line_start_ms: i64,
    plain_body: &str,
    stamps: &[(i64, usize)],
) -> bool {
    if stamps.len() < 2 {
        return false;
    }
    let length = plain_body.trim().chars().count();
    if length == 0 {
        return false;
    }
    let lead = plain_body.chars().count() - plain_body.trim_start().chars().count();
    let mut prev: Option<(i64, usize)> = None;
    for &(ms, raw_at) in stamps {
        let at = raw_at.saturating_sub(lead);
        if at > length {
            return false;
        }
        if prev.is_none() && ms < line_start_ms {
            return false;
        }
        if let Some((prev_ms, prev_at)) = prev
            && (ms < prev_ms || at <= prev_at)
        {
            return false;
        }
        prev = Some((ms, at));
    }
    prev.is_some_and(|(_, last_at)| last_at == length)
}

fn format_centis(ms: i64) -> String {
    let centis = ((ms.max(0) + 5) / 10) as u64;
    format!(
        "{:02}:{:02}.{:02}",
        centis / 6000,
        (centis % 6000) / 100,
        centis % 100
    )
}

fn is_digits(value: &str, min: usize, max: usize) -> bool {
    (min..=max).contains(&value.len()) && value.bytes().all(|byte| byte.is_ascii_digit())
}

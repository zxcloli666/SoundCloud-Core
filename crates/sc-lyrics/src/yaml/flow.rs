use super::scalar::{YamlError, parse_i64, parse_scalar, split_flow, split_kv, strip_comment};
use super::words::{MAX_LINES, MAX_TOTAL_WORDS, MAX_WORDS_PER_LINE, RawLine, RawWord};

pub(crate) fn parse_flow_lines(
    raw: &str,
    line: usize,
    out: &mut Vec<RawLine>,
    total_words: &mut usize,
) -> Result<(), YamlError> {
    let inner = raw[1..raw.len() - 1].trim();
    if inner.is_empty() {
        return Ok(());
    }
    for entry in split_flow(inner, line)? {
        if out.len() >= MAX_LINES {
            return Err(YamlError { line });
        }
        let mut item = RawLine {
            line,
            ..Default::default()
        };
        apply_flow_line(&mut item, entry.trim(), line, total_words)?;
        out.push(item);
    }
    Ok(())
}

pub(crate) fn apply_flow_line(
    item: &mut RawLine,
    raw: &str,
    line: usize,
    total_words: &mut usize,
) -> Result<(), YamlError> {
    let body = strip_comment(raw).trim();
    let Some(inner) = body.strip_prefix('{').and_then(|s| s.strip_suffix('}')) else {
        return Err(YamlError { line });
    };
    for pair in split_flow(inner, line)? {
        let Some((key, val)) = split_kv(pair.trim()) else {
            return Err(YamlError { line });
        };
        match key {
            "text" => item.text = Some(parse_scalar(val, line)?),
            "start_ms" => item.start_ms = Some(parse_i64(val, line)?),
            "end_ms" => {
                let clean = val.trim();
                if clean.is_empty() || clean == "null" || clean == "~" {
                    item.end_ms = None;
                } else {
                    item.end_ms = Some(parse_i64(val, line)?);
                }
            }
            "words" => {
                let clean = val.trim();
                if !clean.is_empty() && clean != "[]" && clean != "null" && clean != "~" {
                    if !(clean.starts_with('[') && clean.ends_with(']')) {
                        return Err(YamlError { line });
                    }
                    parse_flow_words(clean, line, &mut item.words, total_words)?;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

pub(crate) fn parse_flow_words(
    raw: &str,
    line: usize,
    out: &mut Vec<RawWord>,
    total_words: &mut usize,
) -> Result<(), YamlError> {
    let inner = raw[1..raw.len() - 1].trim();
    if inner.is_empty() {
        return Ok(());
    }
    for entry in split_flow(inner, line)? {
        if out.len() >= MAX_WORDS_PER_LINE || *total_words >= MAX_TOTAL_WORDS {
            return Err(YamlError { line });
        }
        let mut word = RawWord {
            line,
            ..Default::default()
        };
        apply_flow_word(&mut word, entry.trim(), line)?;
        out.push(word);
        *total_words += 1;
    }
    Ok(())
}

pub(crate) fn apply_flow_word(word: &mut RawWord, raw: &str, line: usize) -> Result<(), YamlError> {
    let body = strip_comment(raw).trim();
    let Some(inner) = body.strip_prefix('{').and_then(|s| s.strip_suffix('}')) else {
        return Err(YamlError { line });
    };
    for pair in split_flow(inner, line)? {
        apply_word_field(word, pair.trim(), line)?;
    }
    Ok(())
}

pub(crate) fn apply_word_field(
    word: &mut RawWord,
    trimmed: &str,
    line: usize,
) -> Result<(), YamlError> {
    let Some((key, val)) = split_kv(trimmed) else {
        return Err(YamlError { line });
    };
    match key {
        "text" => word.text = Some(parse_scalar(val, line)?),
        "start_ms" => word.start_ms = Some(parse_i64(val, line)?),
        _ => {}
    }
    Ok(())
}

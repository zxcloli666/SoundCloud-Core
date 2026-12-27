use super::flow::{apply_flow_word, apply_word_field, parse_flow_words};
use super::scalar::{YamlError, leading_spaces, strip_comment, strip_dash};

pub(crate) const MAX_YAML_BYTES: usize = 128 * 1024;
pub(crate) const MAX_LINES: usize = 2000;
pub(crate) const MAX_WORDS_PER_LINE: usize = 200;
pub(crate) const MAX_TOTAL_WORDS: usize = 20_000;

#[derive(Debug, Default)]
pub(crate) struct RawFile {
    pub version: Option<String>,
    pub lines: Vec<RawLine>,
}

#[derive(Debug, Default)]
pub(crate) struct RawLine {
    pub line: usize,
    pub text: Option<String>,
    pub start_ms: Option<i64>,
    pub end_ms: Option<i64>,
    pub words: Vec<RawWord>,
}

#[derive(Debug, Default)]
pub(crate) struct RawWord {
    pub line: usize,
    pub text: Option<String>,
    pub start_ms: Option<i64>,
}

pub(crate) fn parse_words(
    rows: &[&str],
    header: usize,
    key_indent: usize,
    val: &str,
    out: &mut Vec<RawWord>,
    total_words: &mut usize,
) -> Result<usize, YamlError> {
    let val = strip_comment(val).trim();
    if !val.is_empty() {
        if val == "[]" || val == "null" || val == "~" {
            return Ok(header + 1);
        }
        if val.starts_with('[') && val.ends_with(']') {
            parse_flow_words(val, header, out, total_words)?;
            return Ok(header + 1);
        }
        return Err(YamlError { line: header });
    }
    let mut idx = header + 1;
    let mut word_indent: Option<usize> = None;
    while idx < rows.len() {
        let trimmed = rows[idx].trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            idx += 1;
            continue;
        }
        let indent = leading_spaces(rows[idx]);
        if indent < key_indent {
            break;
        }
        let Some(rest) = strip_dash(trimmed) else {
            break;
        };
        let target = *word_indent.get_or_insert(indent);
        if indent != target {
            if indent < target {
                break;
            }
            return Err(YamlError { line: idx });
        }
        if out.len() >= MAX_WORDS_PER_LINE || *total_words >= MAX_TOTAL_WORDS {
            return Err(YamlError { line: idx });
        }
        idx = parse_word_item(rows, idx, target, rest, out, total_words)?;
    }
    Ok(idx)
}

fn parse_word_item(
    rows: &[&str],
    start: usize,
    target: usize,
    rest: &str,
    out: &mut Vec<RawWord>,
    total_words: &mut usize,
) -> Result<usize, YamlError> {
    let mut word = RawWord {
        line: start,
        ..Default::default()
    };
    let rest = rest.trim();
    if rest.starts_with('{') {
        apply_flow_word(&mut word, rest, start)?;
        out.push(word);
        *total_words += 1;
        return Ok(start + 1);
    }
    if !rest.is_empty() {
        apply_word_field(&mut word, rest, start)?;
    }
    let mut idx = start + 1;
    while idx < rows.len() {
        let sub = rows[idx].trim();
        if sub.is_empty() || sub.starts_with('#') {
            idx += 1;
            continue;
        }
        if leading_spaces(rows[idx]) <= target {
            break;
        }
        apply_word_field(&mut word, sub, idx)?;
        idx += 1;
    }
    out.push(word);
    *total_words += 1;
    Ok(idx)
}

use super::flow::{apply_flow_line, parse_flow_lines};
use super::scalar::{
    YamlError, leading_spaces, parse_i64, parse_scalar, split_kv, strip_comment, strip_dash,
};
use super::words::{MAX_LINES, MAX_YAML_BYTES, RawFile, RawLine, parse_words};

pub(crate) fn parse_file(source: &str) -> Result<RawFile, YamlError> {
    if source.len() > MAX_YAML_BYTES || source.contains('\0') {
        return Err(YamlError { line: 0 });
    }
    let rows: Vec<&str> = source.split('\n').collect();
    let mut file = RawFile::default();
    let mut idx = 0usize;
    let mut total_words = 0usize;
    while idx < rows.len() {
        let row = rows[idx];
        let trimmed = row.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed == "---" || trimmed == "..." {
            idx += 1;
            continue;
        }
        let indent = leading_spaces(row);
        if indent != 0 {
            return Err(YamlError { line: idx });
        }
        let Some((key, val)) = split_kv(trimmed) else {
            return Err(YamlError { line: idx });
        };
        match key {
            "version" => {
                file.version = Some(parse_scalar(val, idx)?);
                idx += 1;
            }
            "lines" => {
                idx = parse_lines(&rows, idx, val, &mut file.lines, &mut total_words)?;
            }
            _ => {
                idx = skip_value(&rows, idx, indent, val);
            }
        }
    }
    Ok(file)
}

fn parse_lines(
    rows: &[&str],
    header: usize,
    val: &str,
    out: &mut Vec<RawLine>,
    total_words: &mut usize,
) -> Result<usize, YamlError> {
    let val = strip_comment(val).trim();
    if !val.is_empty() {
        if val == "[]" {
            return Ok(header + 1);
        }
        if val.starts_with('[') && val.ends_with(']') {
            parse_flow_lines(val, header, out, total_words)?;
            return Ok(header + 1);
        }
        return Err(YamlError { line: header });
    }
    let mut idx = header + 1;
    let mut list_indent: Option<usize> = None;
    while idx < rows.len() {
        let trimmed = rows[idx].trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            idx += 1;
            continue;
        }
        if trimmed == "..." {
            return Ok(idx + 1);
        }
        let indent = leading_spaces(rows[idx]);
        let item_body = strip_dash(trimmed);
        match (list_indent, item_body) {
            (None, Some(rest)) => {
                list_indent = Some(indent);
                idx = parse_line_item(rows, idx, indent, rest, out, total_words)?;
            }
            (Some(want), Some(rest)) if indent == want => {
                idx = parse_line_item(rows, idx, indent, rest, out, total_words)?;
            }
            (_, None) if indent == 0 => break,
            (Some(want), _) if indent < want => break,
            _ => return Err(YamlError { line: idx }),
        }
    }
    Ok(idx)
}

fn parse_line_item(
    rows: &[&str],
    start: usize,
    list_indent: usize,
    rest: &str,
    out: &mut Vec<RawLine>,
    total_words: &mut usize,
) -> Result<usize, YamlError> {
    if out.len() >= MAX_LINES {
        return Err(YamlError { line: start });
    }
    let mut item = RawLine {
        line: start,
        ..Default::default()
    };
    let rest = rest.trim();
    if rest.starts_with('{') {
        apply_flow_line(&mut item, rest, start, total_words)?;
        out.push(item);
        return Ok(start + 1);
    }
    let mut idx = start + 1;
    if !rest.is_empty() {
        let field_col = rows[start].len().saturating_sub(rest.len());
        idx = apply_line_field(rows, start, field_col, rest, &mut item, total_words)?;
    }
    while idx < rows.len() {
        let trimmed = rows[idx].trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            idx += 1;
            continue;
        }
        let indent = leading_spaces(rows[idx]);
        if indent <= list_indent {
            break;
        }
        idx = apply_line_field(rows, idx, indent, trimmed, &mut item, total_words)?;
    }
    out.push(item);
    Ok(idx)
}

fn apply_line_field(
    rows: &[&str],
    line_idx: usize,
    field_indent: usize,
    trimmed: &str,
    item: &mut RawLine,
    total_words: &mut usize,
) -> Result<usize, YamlError> {
    let Some((key, val)) = split_kv(trimmed) else {
        return Err(YamlError { line: line_idx });
    };
    match key {
        "text" => {
            item.text = Some(parse_scalar(val, line_idx)?);
            Ok(line_idx + 1)
        }
        "start_ms" => {
            item.start_ms = Some(parse_i64(val, line_idx)?);
            Ok(line_idx + 1)
        }
        "end_ms" => {
            let clean = strip_comment(val).trim();
            if clean.is_empty() || clean == "null" || clean == "~" {
                item.end_ms = None;
            } else {
                item.end_ms = Some(parse_i64(val, line_idx)?);
            }
            Ok(line_idx + 1)
        }
        "words" => parse_words(
            rows,
            line_idx,
            field_indent,
            val,
            &mut item.words,
            total_words,
        ),
        _ => Ok(skip_value(rows, line_idx, field_indent, val)),
    }
}

fn skip_value(rows: &[&str], header: usize, parent_indent: usize, val: &str) -> usize {
    let clean = strip_comment(val).trim();
    let allow_seq = clean.is_empty();
    let is_block_scalar = clean.starts_with('|') || clean.starts_with('>');
    if !allow_seq && !is_block_scalar {
        return header + 1;
    }
    let mut idx = header + 1;
    while idx < rows.len() {
        let trimmed = rows[idx].trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            idx += 1;
            continue;
        }
        let indent = leading_spaces(rows[idx]);
        if indent > parent_indent
            || (allow_seq && indent == parent_indent && strip_dash(trimmed).is_some())
        {
            idx += 1;
            continue;
        }
        break;
    }
    idx
}

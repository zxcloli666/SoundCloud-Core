#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct YamlError {
    pub line: usize,
}

pub(crate) fn leading_spaces(line: &str) -> usize {
    line.bytes().take_while(|&b| b == b' ').count()
}

pub(crate) fn strip_dash(trimmed: &str) -> Option<&str> {
    let rest = trimmed.strip_prefix('-')?;
    if rest.is_empty() || rest.starts_with([' ', '\t']) {
        Some(rest.trim_start())
    } else {
        None
    }
}

pub(crate) fn split_kv(line: &str) -> Option<(&str, &str)> {
    let bytes = line.as_bytes();
    for (idx, &b) in bytes.iter().enumerate() {
        if b == b':' && (idx + 1 == bytes.len() || bytes[idx + 1].is_ascii_whitespace()) {
            let key = line[..idx].trim();
            if key.is_empty() {
                return None;
            }
            return Some((key, line[idx + 1..].trim_start()));
        }
    }
    None
}

pub(crate) fn parse_i64(raw: &str, line: usize) -> Result<i64, YamlError> {
    strip_comment(raw)
        .trim()
        .parse::<i64>()
        .map_err(|_| YamlError { line })
}

pub(crate) fn parse_scalar(raw: &str, line: usize) -> Result<String, YamlError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    if trimmed.starts_with(['&', '*']) {
        return Err(YamlError { line });
    }
    if let Some(rest) = trimmed.strip_prefix('\'') {
        return parse_single_quoted(rest, line);
    }
    if let Some(rest) = trimmed.strip_prefix('"') {
        return parse_double_quoted(rest, line);
    }
    Ok(strip_comment(trimmed).trim_end().to_owned())
}

fn parse_single_quoted(rest: &str, line: usize) -> Result<String, YamlError> {
    let mut out = String::with_capacity(rest.len());
    let mut chars = rest.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\'' {
            if chars.peek() == Some(&'\'') {
                chars.next();
                out.push('\'');
                continue;
            }
            let tail: String = chars.collect();
            if !strip_comment(&tail).trim().is_empty() {
                return Err(YamlError { line });
            }
            return Ok(out);
        }
        out.push(ch);
    }
    Err(YamlError { line })
}

fn parse_double_quoted(rest: &str, line: usize) -> Result<String, YamlError> {
    let mut out = String::with_capacity(rest.len());
    let mut chars = rest.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '"' => {
                let tail: String = chars.collect();
                if !strip_comment(&tail).trim().is_empty() {
                    return Err(YamlError { line });
                }
                return Ok(out);
            }
            '\\' => match chars.next() {
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some('/') => out.push('/'),
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some('0') => out.push('\0'),
                Some('x') => out.push(parse_hex(&mut chars, 2, line)?),
                Some('u') => out.push(parse_hex(&mut chars, 4, line)?),
                Some('U') => out.push(parse_hex(&mut chars, 8, line)?),
                _ => return Err(YamlError { line }),
            },
            _ => out.push(ch),
        }
    }
    Err(YamlError { line })
}

fn parse_hex(
    chars: &mut std::iter::Peekable<std::str::Chars<'_>>,
    count: usize,
    line: usize,
) -> Result<char, YamlError> {
    let mut code = 0u32;
    for _ in 0..count {
        let digit = chars
            .next()
            .and_then(|c| c.to_digit(16))
            .ok_or(YamlError { line })?;
        code = (code << 4) | digit;
    }
    char::from_u32(code).ok_or(YamlError { line })
}

pub(crate) fn split_flow(text: &str, line: usize) -> Result<Vec<&str>, YamlError> {
    let mut items = Vec::new();
    let bytes = text.as_bytes();
    let mut start = 0usize;
    let mut depth = 0usize;
    let mut quote = 0u8;
    let mut can_quote = true;
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if quote == b'\'' {
            if b == b'\'' {
                if bytes.get(i + 1) == Some(&b'\'') {
                    i += 2;
                    continue;
                }
                quote = 0;
                can_quote = false;
            }
        } else if quote == b'"' {
            if b == b'\\' {
                i += 2;
                continue;
            }
            if b == b'"' {
                quote = 0;
                can_quote = false;
            }
        } else {
            match b {
                b' ' | b'\t' => {}
                b'\'' | b'"' if can_quote => quote = b,
                b'{' | b'[' => {
                    depth += 1;
                    can_quote = true;
                }
                b'}' | b']' => {
                    if depth == 0 {
                        return Err(YamlError { line });
                    }
                    depth -= 1;
                    can_quote = false;
                }
                b',' if depth == 0 => {
                    items.push(&text[start..i]);
                    start = i + 1;
                    can_quote = true;
                }
                b',' => can_quote = true,
                b':' if bytes
                    .get(i + 1)
                    .is_none_or(|n| n.is_ascii_whitespace() || matches!(n, b',' | b'}' | b']')) =>
                {
                    can_quote = true;
                }
                _ => can_quote = false,
            }
        }
        i += 1;
    }
    if quote != 0 || depth != 0 {
        return Err(YamlError { line });
    }
    let tail = &text[start..];
    if !tail.trim().is_empty() {
        items.push(tail);
    }
    Ok(items)
}

pub(crate) fn strip_comment(text: &str) -> &str {
    let bytes = text.as_bytes();
    let mut quote = 0u8;
    let mut can_quote = true;
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if quote == b'\'' {
            if b == b'\'' {
                if bytes.get(i + 1) == Some(&b'\'') {
                    i += 2;
                    continue;
                }
                quote = 0;
                can_quote = false;
            }
        } else if quote == b'"' {
            if b == b'\\' {
                i += 2;
                continue;
            }
            if b == b'"' {
                quote = 0;
                can_quote = false;
            }
        } else {
            match b {
                b' ' | b'\t' => {}
                b'\'' | b'"' if can_quote => quote = b,
                b'#' if i == 0 || bytes[i - 1].is_ascii_whitespace() => return &text[..i],
                b'{' | b'[' | b',' => can_quote = true,
                b':' if bytes
                    .get(i + 1)
                    .is_none_or(|n| n.is_ascii_whitespace() || matches!(n, b',' | b'}' | b']')) =>
                {
                    can_quote = true;
                }
                _ => can_quote = false,
            }
        }
        i += 1;
    }
    text
}

use crate::model::{NewsBlock, NewsInline};
use crate::rules::is_http_url;

pub fn parse_markdown(input: &str) -> Vec<NewsBlock> {
    let lines: Vec<&str> = input.lines().collect();
    let mut blocks = Vec::new();
    let mut i = 0;

    while i < lines.len() {
        let trimmed = lines[i].trim();
        if trimmed.is_empty() {
            i += 1;
            continue;
        }
        if trimmed == "---" {
            blocks.push(NewsBlock::Divider);
            i += 1;
            continue;
        }
        if let Some(rest) = lines[i].strip_prefix("### ") {
            blocks.push(NewsBlock::Heading {
                level: 3,
                inlines: parse_inlines(rest.trim()),
            });
            i += 1;
            continue;
        }
        if let Some(rest) = lines[i].strip_prefix("## ") {
            blocks.push(NewsBlock::Heading {
                level: 2,
                inlines: parse_inlines(rest.trim()),
            });
            i += 1;
            continue;
        }
        if lines[i].starts_with("- ") {
            let mut items = Vec::new();
            while i < lines.len() {
                let Some(rest) = lines[i].strip_prefix("- ") else {
                    break;
                };
                items.push(parse_inlines(rest.trim()));
                i += 1;
            }
            blocks.push(NewsBlock::List { items });
            continue;
        }
        if lines[i].starts_with("> ") || trimmed == ">" {
            let mut quote = Vec::new();
            while i < lines.len() {
                if let Some(rest) = lines[i].strip_prefix("> ") {
                    quote.push(rest.trim());
                    i += 1;
                } else if lines[i].trim() == ">" {
                    quote.push("");
                    i += 1;
                } else {
                    break;
                }
            }
            let joined = quote
                .into_iter()
                .filter(|line| !line.is_empty())
                .collect::<Vec<_>>()
                .join(" ");
            blocks.push(NewsBlock::Quote {
                inlines: parse_inlines(&joined),
            });
            continue;
        }
        let mut para = Vec::new();
        while i < lines.len() {
            let line = lines[i];
            let t = line.trim();
            if t.is_empty()
                || t == "---"
                || line.starts_with("## ")
                || line.starts_with("### ")
                || line.starts_with("- ")
                || line.starts_with("> ")
                || t == ">"
            {
                break;
            }
            para.push(t);
            i += 1;
        }
        blocks.push(NewsBlock::Paragraph {
            inlines: parse_inlines(&para.join(" ")),
        });
    }

    blocks
}

pub fn plain_snippet(summary: Option<&str>, blocks: &[NewsBlock]) -> String {
    if let Some(text) = summary
        && !text.is_empty()
    {
        return text.to_owned();
    }
    let mut out = String::new();
    for block in blocks {
        let slice = match block {
            NewsBlock::Paragraph { inlines }
            | NewsBlock::Heading { inlines, .. }
            | NewsBlock::Quote { inlines } => Some(inlines.as_slice()),
            NewsBlock::List { items } => items.first().map(Vec::as_slice),
            NewsBlock::Divider => None,
        };
        if let Some(inlines) = slice {
            for inline in inlines {
                match inline {
                    NewsInline::Text { text }
                    | NewsInline::Bold { text }
                    | NewsInline::Italic { text }
                    | NewsInline::Code { text } => out.push_str(text),
                    NewsInline::Link { label, .. } => out.push_str(label),
                }
            }
            if !out.is_empty() {
                break;
            }
        }
    }
    truncate_chars(out.trim(), 160)
}

fn parse_inlines(input: &str) -> Vec<NewsInline> {
    let bytes = input.as_bytes();
    let mut out = Vec::new();
    let mut buf = String::new();
    let mut i = 0;

    while i < bytes.len() {
        match bytes[i] {
            b'\\' if i + 1 < bytes.len() && is_escapable(bytes[i + 1]) => {
                buf.push(bytes[i + 1] as char);
                i += 2;
            }
            b'`' => {
                if let Some((text, next)) = read_code(input, i) {
                    flush_text(&mut out, &mut buf);
                    out.push(NewsInline::Code { text });
                    i = next;
                } else {
                    buf.push('`');
                    i += 1;
                }
            }
            b'*' if bytes.get(i + 1) == Some(&b'*') => {
                if let Some((text, next)) = read_delimited(input, i, "**") {
                    flush_text(&mut out, &mut buf);
                    out.push(NewsInline::Bold { text });
                    i = next;
                } else {
                    buf.push_str("**");
                    i += 2;
                }
            }
            b'*' => {
                if let Some((text, next)) = read_italic(input, i) {
                    flush_text(&mut out, &mut buf);
                    out.push(NewsInline::Italic { text });
                    i = next;
                } else {
                    buf.push('*');
                    i += 1;
                }
            }
            b'[' if i == 0 || bytes[i - 1] != b'!' => {
                if let Some((label, url, next)) = read_link(input, i) {
                    flush_text(&mut out, &mut buf);
                    out.push(NewsInline::Link { label, url });
                    i = next;
                } else {
                    buf.push('[');
                    i += 1;
                }
            }
            _ => {
                let ch = input[i..].chars().next().unwrap();
                buf.push(ch);
                i += ch.len_utf8();
            }
        }
    }
    flush_text(&mut out, &mut buf);
    out
}

fn is_escapable(b: u8) -> bool {
    matches!(b, b'\\' | b'*' | b'`' | b'[' | b']' | b'(' | b')')
}

fn flush_text(out: &mut Vec<NewsInline>, buf: &mut String) {
    if buf.is_empty() {
        return;
    }
    let text = std::mem::take(buf);
    if let Some(NewsInline::Text { text: prev }) = out.last_mut() {
        prev.push_str(&text);
    } else {
        out.push(NewsInline::Text { text });
    }
}

fn read_code(input: &str, start: usize) -> Option<(String, usize)> {
    let rest = &input[start + 1..];
    let end = rest.find('`')?;
    if end == 0 {
        return None;
    }
    Some((rest[..end].to_owned(), start + 1 + end + 1))
}

fn read_delimited(input: &str, start: usize, delim: &str) -> Option<(String, usize)> {
    let rest = &input[start + delim.len()..];
    let end = rest.find(delim)?;
    let inner = &rest[..end];
    if inner.is_empty() {
        return None;
    }
    Some((inner.to_owned(), start + delim.len() + end + delim.len()))
}

fn read_italic(input: &str, start: usize) -> Option<(String, usize)> {
    let rest = &input[start + 1..];
    let bytes = rest.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            i += 2;
            continue;
        }
        if bytes[i] == b'*' {
            if bytes.get(i + 1) == Some(&b'*') {
                i += 2;
                continue;
            }
            if i == 0 {
                return None;
            }
            return Some((rest[..i].to_owned(), start + 1 + i + 1));
        }
        i += 1;
    }
    None
}

fn read_link(input: &str, start: usize) -> Option<(String, String, usize)> {
    let bytes = input.as_bytes();
    let mut close_bracket = start + 1;
    while close_bracket < bytes.len() && bytes[close_bracket] != b']' {
        if bytes[close_bracket] == b'\\' && close_bracket + 1 < bytes.len() {
            close_bracket += 2;
        } else {
            close_bracket += 1;
        }
    }
    if close_bracket >= bytes.len() || bytes.get(close_bracket + 1) != Some(&b'(') {
        return None;
    }
    let label = input[start + 1..close_bracket].trim();
    if label.is_empty() {
        return None;
    }
    let mut depth = 1usize;
    let mut end = close_bracket + 2;
    while end < bytes.len() && depth > 0 {
        if bytes[end] == b'\\' && end + 1 < bytes.len() {
            end += 2;
            continue;
        }
        if bytes[end] == b'(' {
            depth += 1;
        } else if bytes[end] == b')' {
            depth -= 1;
        }
        end += 1;
    }
    if depth != 0 {
        return None;
    }
    let url = &input[close_bracket + 2..end - 1];
    if !is_http_url(url) {
        return None;
    }
    Some((label.to_owned(), url.to_owned(), end))
}

fn truncate_chars(text: &str, max: usize) -> String {
    let mut chars = text.chars();
    let truncated: String = chars.by_ref().take(max).collect();
    if chars.next().is_some() {
        format!("{}...", truncated.trim_end())
    } else {
        truncated
    }
}

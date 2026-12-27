mod flow;
mod parse;
mod scalar;
mod words;

use parse::parse_file;
use scalar::{YamlError, leading_spaces, split_kv};
use words::{RawLine, RawWord};

const MAX_MS: i64 = 6 * 60 * 60 * 1000;
const END_SLACK_MS: i64 = 200;
const PAUSE_MS: i64 = 1000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RenderedYaml {
    pub synced_lrc: String,
    pub synced_words: Option<String>,
    pub lines: usize,
}

struct Line {
    text: String,
    start: i64,
    end: Option<i64>,
    tags: Option<Tags>,
}

struct Tags {
    words: Vec<(usize, i64)>,
    closing: i64,
}

pub(crate) fn looks_like_yaml(text: &str) -> bool {
    let mut has_version = false;
    let mut has_lines = false;
    for row in text.split('\n') {
        let trimmed = row.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed == "---" || trimmed == "..." {
            continue;
        }
        if leading_spaces(row) != 0 {
            continue;
        }
        if let Some((key, _)) = split_kv(trimmed) {
            if key == "version" {
                has_version = true;
            } else if key == "lines" {
                has_lines = true;
            }
        }
    }
    has_version && has_lines
}

pub(crate) fn render(source: &str) -> Result<RenderedYaml, YamlError> {
    let file = parse_file(source)?;
    if file.version.as_deref() != Some("1.0") {
        return Err(YamlError { line: 0 });
    }
    let lines = checked_lines(file.lines)?;
    let has_any_words = lines.iter().any(|line| line.tags.is_some());
    let synced_lrc = render_lines(&lines, |line| line.text.clone());
    let synced_words = has_any_words.then(|| render_lines(&lines, tagged_text));
    Ok(RenderedYaml {
        synced_lrc,
        synced_words,
        lines: lines.len(),
    })
}

fn checked_lines(raw: Vec<RawLine>) -> Result<Vec<Line>, YamlError> {
    let mut lines: Vec<Line> = Vec::new();
    for item in raw {
        let raw_text = item.text.ok_or(YamlError { line: item.line })?;
        let text = raw_text.trim();
        if text.is_empty() {
            continue;
        }
        if text.contains(['\n', '\r', '\0']) {
            return Err(YamlError { line: item.line });
        }
        let start = item.start_ms.ok_or(YamlError { line: item.line })?;
        let in_order = lines.last().is_none_or(|last| start >= last.start);
        let end_valid = item
            .end_ms
            .is_none_or(|end| (start..=MAX_MS).contains(&end));
        if !(0..=MAX_MS).contains(&start) || !in_order || !end_valid {
            return Err(YamlError { line: item.line });
        }
        let tags = if item.words.is_empty() {
            None
        } else {
            Some(word_tags(text, start, item.end_ms, &item.words, item.line)?)
        };
        lines.push(Line {
            text: text.to_owned(),
            start,
            end: item.end_ms,
            tags,
        });
    }
    if lines.is_empty() {
        return Err(YamlError { line: 0 });
    }
    Ok(lines)
}

fn word_tags(
    text: &str,
    start: i64,
    end: Option<i64>,
    raw_words: &[RawWord],
    line_idx: usize,
) -> Result<Tags, YamlError> {
    let mut words: Vec<(&str, i64, usize)> = Vec::with_capacity(raw_words.len());
    for raw in raw_words {
        let word_text = raw.text.as_deref().ok_or(YamlError { line: raw.line })?;
        let word_start = raw.start_ms.ok_or(YamlError { line: raw.line })?;
        words.push((word_text, word_start, raw.line));
    }
    let last = words.last().ok_or(YamlError { line: line_idx })?.1;
    if words[0].1 < start || last > MAX_MS {
        return Err(YamlError { line: words[0].2 });
    }
    if end.is_some_and(|end| last > end + END_SLACK_MS) {
        return Err(YamlError {
            line: words.last().map_or(line_idx, |w| w.2),
        });
    }
    for pair in words.windows(2) {
        if pair[1].1 <= pair[0].1 {
            return Err(YamlError { line: pair[1].2 });
        }
    }
    for &(word_text, _, row) in &words {
        if letters(word_text).is_empty() {
            return Err(YamlError { line: row });
        }
    }
    let joined: String = words.iter().map(|&(word_text, _, _)| word_text).collect();
    if letters(&joined) != letters(text) {
        return Err(YamlError { line: line_idx });
    }
    let closing = end.unwrap_or(last).max(last);
    let offsets = word_offsets(text, &words)?;
    let mut moment = start;
    let tagged = offsets
        .into_iter()
        .zip(&words)
        .map(|(offset, &(_, word_start, _))| {
            moment = word_start.max(moment).min(closing);
            (offset, moment)
        })
        .collect();
    Ok(Tags {
        words: tagged,
        closing,
    })
}

fn word_offsets(text: &str, words: &[(&str, i64, usize)]) -> Result<Vec<usize>, YamlError> {
    let mut cursor = 0;
    let mut offsets = Vec::with_capacity(words.len());
    for &(word_text, _, row) in words {
        let word = word_text.trim();
        let found = text[cursor..]
            .find(word)
            .map(|pos| cursor + pos)
            .ok_or(YamlError { line: row })?;
        offsets.push(found);
        cursor = found + word.len();
    }
    Ok(offsets)
}

fn letters(text: &str) -> String {
    text.chars()
        .filter(|character| character.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn render_lines(lines: &[Line], body: impl Fn(&Line) -> String) -> String {
    let mut rendered: Vec<String> = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        if let Some(previous) = index.checked_sub(1).map(|i| &lines[i])
            && let Some(end) = previous.end
            && line.start - end >= PAUSE_MS
        {
            rendered.push(timestamp(end));
        }
        rendered.push(format!("{}{}", timestamp(line.start), body(line)));
    }
    rendered.join("\n")
}

fn tagged_text(line: &Line) -> String {
    let Some(tags) = &line.tags else {
        return line.text.clone();
    };
    let mut text = String::with_capacity(line.text.len() + (tags.words.len() + 1) * 11);
    let mut cursor = 0;
    for &(offset, moment) in &tags.words {
        text.push_str(&line.text[cursor..offset]);
        text.push_str(&word_tag(moment));
        cursor = offset;
    }
    text.push_str(&line.text[cursor..]);
    text.push_str(&word_tag(tags.closing));
    text
}

fn timestamp(milliseconds: i64) -> String {
    format!("[{}]", clock(milliseconds))
}

fn word_tag(milliseconds: i64) -> String {
    format!("<{}>", clock(milliseconds))
}

fn clock(milliseconds: i64) -> String {
    let centis = (milliseconds + 5) / 10;
    format!(
        "{:02}:{:02}.{:02}",
        centis / 6000,
        centis % 6000 / 100,
        centis % 100
    )
}

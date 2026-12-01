use crate::parse::Parsed;
use crate::view::{LyricLine, Mark};

const PAUSE_GAP: f64 = 4.5;
const PAUSE_MIN: f64 = 1.0;
const FIRST_PAUSE_AT: f64 = 0.05;
const SECONDS_PER_CHAR: f64 = 0.12;
const SPAN_SLACK: f64 = 1.0;
const FALLBACK_LINE: f64 = 2.6;
const MIN_LINE: f64 = 0.4;

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Display {
    pub lines: Vec<LyricLine>,
    pub until: Vec<Option<f64>>,
}

struct Row<'a> {
    line: LyricLine,
    source: Option<&'a Parsed>,
    until: Option<f64>,
}

pub(crate) fn shift(lines: &[Parsed], offset: f64) -> Vec<Parsed> {
    lines
        .iter()
        .map(|line| Parsed {
            time: (line.time + offset).max(0.0),
            text: line.text.clone(),
            words: line.words.clone().map(|mut words| {
                for stamp in &mut words.stamps {
                    stamp.time = (stamp.time + offset).max(0.0);
                }
                words.end = (words.end + offset).max(0.0);
                words
            }),
        })
        .collect()
}

pub(crate) fn build(lines: &[Parsed]) -> Display {
    let mut rows: Vec<Row> = Vec::new();
    let mut prev: Option<&Parsed> = None;
    let mut prev_end: Option<f64> = None;
    for cur in lines {
        if cur.text.is_empty() {
            if prev.is_some() {
                prev_end.get_or_insert(cur.time);
            }
            continue;
        }
        if let Some(before) = prev {
            let start = prev_end
                .unwrap_or_else(|| before.time + span(&before.text).min(cur.time - before.time));
            let long_gap = cur.time - before.time >= PAUSE_GAP;
            if long_gap && cur.time - start >= PAUSE_MIN {
                rows.push(pause(start, cur.time - start - 0.1));
            }
            if let Some(row) = rows.iter_mut().rev().find(|row| row.source.is_some()) {
                row.until = prev_end;
            }
        } else if cur.time >= PAUSE_GAP {
            rows.push(pause(FIRST_PAUSE_AT, (cur.time - 0.1).max(0.5)));
        }
        rows.push(Row {
            line: LyricLine {
                time: cur.time,
                text: cur.text.clone(),
                pause: false,
                duration: None,
                words: false,
                marks: Vec::new(),
            },
            source: Some(cur),
            until: None,
        });
        prev = Some(cur);
        prev_end = None;
    }
    if let Some(row) = rows.iter_mut().rev().find(|row| row.source.is_some()) {
        row.until = prev_end;
    }
    let times: Vec<f64> = rows.iter().map(|row| row.line.time).collect();
    for (index, row) in rows.iter_mut().enumerate() {
        let next = times.get(index + 1).copied();
        let words = word_marks(&row.line, row.source);
        row.line.words = words.is_some();
        row.line.marks = words.unwrap_or_else(|| line_marks(&row.line, next));
    }
    Display {
        until: rows.iter().map(|row| row.until).collect(),
        lines: rows.into_iter().map(|row| row.line).collect(),
    }
}

fn pause(time: f64, duration: f64) -> Row<'static> {
    Row {
        line: LyricLine {
            time,
            text: String::new(),
            pause: true,
            duration: Some(duration),
            words: false,
            marks: Vec::new(),
        },
        source: None,
        until: None,
    }
}

fn span(text: &str) -> f64 {
    text.chars().count() as f64 * SECONDS_PER_CHAR + SPAN_SLACK
}

fn line_marks(line: &LyricLine, next: Option<f64>) -> Vec<Mark> {
    let gap = next.unwrap_or(line.time + FALLBACK_LINE) - line.time;
    let length = if line.pause {
        gap.max(MIN_LINE)
    } else {
        gap.min(span(&line.text)).max(MIN_LINE)
    };
    vec![
        Mark {
            t: line.time,
            p: 0.0,
        },
        Mark {
            t: line.time + length,
            p: 1.0,
        },
    ]
}

fn word_marks(line: &LyricLine, source: Option<&Parsed>) -> Option<Vec<Mark>> {
    let words = source?.words.as_ref()?;
    let animated = |at: usize| {
        line.text
            .chars()
            .take(at)
            .filter(|ch| !ch.is_whitespace())
            .count()
    };
    let total = animated(line.text.chars().count());
    if total == 0 {
        return None;
    }
    let mut marks: Vec<Mark> = words
        .stamps
        .iter()
        .map(|stamp| Mark {
            t: stamp.time,
            p: animated(stamp.at) as f64 / total as f64,
        })
        .collect();
    marks.push(Mark {
        t: words.end,
        p: 1.0,
    });
    Some(marks)
}

pub fn progress(marks: &[Mark], time: f64) -> f64 {
    let Some(at) = marks.iter().rposition(|mark| mark.t <= time) else {
        return 0.0;
    };
    let Some(next) = marks.get(at + 1) else {
        return marks[at].p;
    };
    let from = marks[at];
    if next.t > from.t {
        from.p + (next.p - from.p) * ((time - from.t) / (next.t - from.t)).clamp(0.0, 1.0)
    } else {
        next.p
    }
}

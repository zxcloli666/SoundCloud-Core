use crate::display::Display;

pub(crate) struct Here {
    pub line: Option<usize>,
    pub speech: Option<usize>,
    pub word: Option<usize>,
    pub next: Option<f64>,
}

pub(crate) fn locate(display: &Display, pos: f64, words: bool) -> Here {
    let lines = &display.lines;
    let line = lines
        .partition_point(|line| line.time <= pos)
        .checked_sub(1);
    let speech = line.and_then(|at| lines[..=at].iter().rposition(|line| !line.pause));
    let mut next = lines.get(line.map_or(0, |at| at + 1)).map(|line| line.time);
    let mut word = None;
    if let Some(at) = line {
        let current = &lines[at];
        if let Some(end) = display.until[at].filter(|end| *end > pos) {
            next = earliest(next, end);
        }
        if words && current.words {
            let marks = &current.marks;
            let last = marks.len() - 1;
            if pos < marks[last].t {
                word = marks[..last].iter().rposition(|mark| mark.t <= pos);
                if let Some(upcoming) = marks.iter().find(|mark| mark.t > pos) {
                    next = earliest(next, upcoming.t);
                }
            }
        }
    }
    Here {
        line,
        speech,
        word,
        next,
    }
}

pub(crate) fn sung(display: &Display, line: Option<usize>, pos: f64) -> Option<String> {
    let at = line?;
    let current = &display.lines[at];
    if current.pause || display.until[at].is_some_and(|end| pos >= end) {
        return None;
    }
    let text = current.text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

pub(crate) fn earliest(known: Option<f64>, other: f64) -> Option<f64> {
    Some(known.map_or(other, |known| known.min(other)))
}

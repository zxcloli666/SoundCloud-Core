#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub start: u64,
    pub count: u64,
    pub len: u64,
    pub partial: bool,
}

impl Span {
    pub fn of(header: Option<&str>, len: u64) -> Option<Self> {
        match parse(header, len) {
            Asked::Whole => Some(Self {
                start: 0,
                count: len,
                len,
                partial: false,
            }),
            Asked::Part { start, end } => Some(Self {
                start,
                count: end - start + 1,
                len,
                partial: true,
            }),
            Asked::Unsatisfiable => None,
        }
    }

    pub(crate) fn content_range(&self) -> String {
        format!(
            "bytes {}-{}/{}",
            self.start,
            self.start + self.count - 1,
            self.len
        )
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Asked {
    Whole,
    Part { start: u64, end: u64 },
    Unsatisfiable,
}

fn parse(header: Option<&str>, len: u64) -> Asked {
    let Some(spec) = header.and_then(|value| value.trim().strip_prefix("bytes=")) else {
        return Asked::Whole;
    };
    if spec.contains(',') {
        return Asked::Whole;
    }
    let Some((from, to)) = spec.trim().split_once('-') else {
        return Asked::Whole;
    };
    let (from, to) = (from.trim(), to.trim());
    if from.is_empty() {
        return suffix(to, len);
    }
    let Ok(start) = from.parse::<u64>() else {
        return Asked::Whole;
    };
    let end = if to.is_empty() {
        len.saturating_sub(1)
    } else {
        match to.parse::<u64>() {
            Ok(end) if end >= start => end.min(len.saturating_sub(1)),
            _ => return Asked::Whole,
        }
    };
    if start >= len {
        return Asked::Unsatisfiable;
    }
    Asked::Part { start, end }
}

fn suffix(count: &str, len: u64) -> Asked {
    match count.parse::<u64>() {
        Ok(0) => Asked::Unsatisfiable,
        Ok(_) if len == 0 => Asked::Unsatisfiable,
        Ok(count) => Asked::Part {
            start: len.saturating_sub(count),
            end: len - 1,
        },
        Err(_) => Asked::Whole,
    }
}

#[cfg(test)]
mod tests {
    use super::{Asked, Span, parse};

    #[test]
    fn no_header_is_the_whole_file() {
        assert_eq!(parse(None, 100), Asked::Whole);
    }

    #[test]
    fn an_open_range_runs_to_the_end() {
        assert_eq!(
            parse(Some("bytes=10-"), 100),
            Asked::Part { start: 10, end: 99 }
        );
        assert_eq!(
            parse(Some("bytes=0-"), 100),
            Asked::Part { start: 0, end: 99 }
        );
    }

    #[test]
    fn a_closed_range_is_clamped_to_the_file() {
        assert_eq!(
            parse(Some("bytes=10-19"), 100),
            Asked::Part { start: 10, end: 19 }
        );
        assert_eq!(
            parse(Some("bytes=90-500"), 100),
            Asked::Part { start: 90, end: 99 }
        );
    }

    #[test]
    fn a_suffix_takes_the_tail() {
        assert_eq!(
            parse(Some("bytes=-30"), 100),
            Asked::Part { start: 70, end: 99 }
        );
        assert_eq!(
            parse(Some("bytes=-500"), 100),
            Asked::Part { start: 0, end: 99 }
        );
        assert_eq!(parse(Some("bytes=-0"), 100), Asked::Unsatisfiable);
    }

    #[test]
    fn a_start_past_the_end_is_416() {
        assert_eq!(parse(Some("bytes=100-"), 100), Asked::Unsatisfiable);
        assert_eq!(parse(Some("bytes=150-200"), 100), Asked::Unsatisfiable);
        assert_eq!(parse(Some("bytes=0-"), 0), Asked::Unsatisfiable);
        assert_eq!(parse(Some("bytes=-5"), 0), Asked::Unsatisfiable);
    }

    #[test]
    fn a_broken_header_is_ignored() {
        assert_eq!(parse(Some("bytes=abc"), 100), Asked::Whole);
        assert_eq!(parse(Some("bytes=20-10"), 100), Asked::Whole);
        assert_eq!(parse(Some("items=0-1"), 100), Asked::Whole);
        assert_eq!(parse(Some("bytes=0-1,5-6"), 100), Asked::Whole);
    }

    #[test]
    fn a_span_counts_the_bytes_it_covers() {
        let whole = Span::of(None, 100).unwrap();
        assert_eq!(
            whole,
            Span {
                start: 0,
                count: 100,
                len: 100,
                partial: false
            }
        );
        let part = Span::of(Some("bytes=10-19"), 100).unwrap();
        assert_eq!((part.start, part.count, part.partial), (10, 10, true));
        assert_eq!(part.content_range(), "bytes 10-19/100");
        let tail = Span::of(Some("bytes=-1"), 100).unwrap();
        assert_eq!(tail.content_range(), "bytes 99-99/100");
        assert_eq!(Span::of(Some("bytes=100-"), 100), None);
    }

    #[test]
    fn an_empty_file_is_a_whole_empty_span() {
        let empty = Span::of(None, 0).unwrap();
        assert_eq!((empty.count, empty.partial), (0, false));
        assert_eq!(Span::of(Some("bytes=0-"), 0), None);
    }
}

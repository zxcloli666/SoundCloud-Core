use crate::active::earliest;
use crate::view::Span;

const WINDOW_MS: u64 = 2_000;

pub(crate) struct Here {
    pub active: Option<usize>,
    pub shown: Option<Span>,
    pub next: Option<f64>,
}

pub(crate) fn locate(stamps: &[u32], pos: f64, floating: bool) -> Here {
    let now = (pos.max(0.0) * 1000.0) as u64;
    let at = |index: usize| u64::from(stamps[index]);
    let after = stamps.partition_point(|stamp| u64::from(*stamp) <= now);
    let mut next = (after < stamps.len()).then(|| at(after) as f64 / 1000.0);
    let mut shown = None;
    if floating {
        let from = stamps.partition_point(|stamp| u64::from(*stamp) + WINDOW_MS < now);
        let to = stamps.partition_point(|stamp| u64::from(*stamp) <= now + WINDOW_MS);
        if from < to {
            shown = Some(Span { from, to });
        }
        if to < stamps.len() {
            next = earliest(next, at(to).saturating_sub(WINDOW_MS) as f64 / 1000.0);
        }
        if from < stamps.len() {
            next = earliest(next, (at(from) + WINDOW_MS + 1) as f64 / 1000.0);
        }
    }
    Here {
        active: after.checked_sub(1),
        shown,
        next: next.filter(|time| *time > pos),
    }
}

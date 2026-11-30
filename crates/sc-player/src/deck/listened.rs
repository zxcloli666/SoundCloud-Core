const SEEK_SLACK_SEC: f64 = 0.3;
const MAX_SPARE_MS: f64 = 1000.0;
const STILL_SEC: f64 = 1e-9;

#[derive(Debug, Clone, PartialEq)]
struct Entry {
    token: u64,
    id: Option<String>,
    ms: f64,
    sent: u64,
}

#[derive(Debug, Default)]
pub(crate) struct Meter {
    entry: Option<Entry>,
    parked: Vec<Entry>,
    carried: Option<(String, u64)>,
    last_pos: f64,
    last_at: u64,
    spare: f64,
}

pub(crate) type Report = (String, u64);

impl Meter {
    pub fn begin(&mut self, token: u64) -> Option<Report> {
        let flushed = self.flush();
        self.entry = Some(Entry {
            token,
            id: None,
            ms: 0.0,
            sent: 0,
        });
        flushed
    }

    pub fn identify(&mut self, token: u64, id: Option<String>) -> Vec<Report> {
        let (waiting, parked): (Vec<Entry>, Vec<Entry>) = std::mem::take(&mut self.parked)
            .into_iter()
            .partition(|entry| entry.token == token);
        self.parked = parked;
        let Some(id) = id else {
            if self
                .entry
                .as_ref()
                .is_some_and(|entry| entry.token == token)
            {
                self.entry = None;
            }
            return Vec::new();
        };
        if let Some(entry) = self.entry.as_mut().filter(|entry| entry.token == token) {
            if let Some((carried, ms)) = &self.carried
                && *carried == id
            {
                entry.ms += *ms as f64;
                entry.sent = *ms;
            }
            entry.id = Some(id.clone());
        }
        let mut reports = Vec::new();
        for mut entry in waiting {
            entry.id = Some(id.clone());
            reports.extend(self.report(&mut entry));
        }
        reports
    }

    pub fn tick(&mut self, pos: f64, at_ms: u64, rate: f64, playing: bool) {
        let gap = at_ms.saturating_sub(self.last_at);
        let advance = pos - self.last_pos;
        self.last_pos = pos;
        self.last_at = at_ms;
        let Some(entry) = self.entry.as_mut() else {
            return;
        };
        let budget = gap as f64 + self.spare;
        if playing && advance.abs() < STILL_SEC {
            self.spare = budget.min(MAX_SPARE_MS);
            return;
        }
        let jumped = advance > budget / 1000.0 * rate.max(1.0) + SEEK_SLACK_SEC;
        if !playing || advance < 0.0 || jumped {
            self.spare = 0.0;
            return;
        }
        let heard = advance / rate.max(f64::MIN_POSITIVE) * 1000.0;
        let counted = heard.min(budget);
        self.spare = (budget - counted).min(MAX_SPARE_MS);
        entry.ms += counted;
    }

    pub fn rebase(&mut self, pos: f64, at_ms: u64) {
        self.last_pos = pos;
        self.last_at = at_ms;
        self.spare = 0.0;
    }

    pub fn snapshot(&mut self) -> Option<Report> {
        let mut entry = self.entry.take()?;
        let report = self.report(&mut entry);
        self.entry = Some(entry);
        report
    }

    pub fn flush(&mut self) -> Option<Report> {
        let mut entry = self.entry.take()?;
        if entry.id.is_none() {
            self.parked.push(entry);
            return None;
        }
        self.report(&mut entry)
    }

    fn report(&mut self, entry: &mut Entry) -> Option<Report> {
        let ms = entry.ms.round() as u64;
        let id = entry.id.clone()?;
        if ms <= entry.sent {
            return None;
        }
        entry.sent = ms;
        self.carried = Some((id.clone(), ms));
        Some((id, ms))
    }
}

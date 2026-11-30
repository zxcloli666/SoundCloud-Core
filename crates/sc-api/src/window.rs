use std::time::Duration;

use tokio::time::Instant;

pub(crate) struct Window {
    span: Duration,
    hits: Vec<Instant>,
}

impl Window {
    pub(crate) const fn new(span: Duration) -> Self {
        Self {
            span,
            hits: Vec::new(),
        }
    }

    pub(crate) fn hit(&mut self, now: Instant) -> usize {
        self.hits
            .retain(|at| now.saturating_duration_since(*at) < self.span);
        self.hits.push(now);
        self.hits.len()
    }

    pub(crate) fn clear(&mut self) {
        self.hits.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_hits_fall_out_of_the_span() {
        let start = Instant::now();
        let mut window = Window::new(Duration::from_secs(15));
        assert_eq!(window.hit(start), 1);
        assert_eq!(window.hit(start + Duration::from_secs(10)), 2);
        assert_eq!(window.hit(start + Duration::from_secs(16)), 2);
        assert_eq!(window.hit(start + Duration::from_secs(40)), 1);
        window.clear();
        assert_eq!(window.hit(start + Duration::from_secs(41)), 1);
    }
}

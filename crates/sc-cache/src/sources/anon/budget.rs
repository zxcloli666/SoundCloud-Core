use std::future::Future;
use std::time::Duration;

use tokio::time::Instant;

const RESOLVE_BUDGET: Duration = Duration::from_secs(15);

pub(super) struct ResolveBudget {
    pub(super) left: Duration,
}

impl ResolveBudget {
    pub(super) fn new() -> Self {
        Self {
            left: RESOLVE_BUDGET,
        }
    }

    pub(super) fn is_spent(&self) -> bool {
        self.left.is_zero()
    }

    pub(super) async fn spend<T>(
        &mut self,
        step: impl Future<Output = Result<T, String>>,
    ) -> Result<T, String> {
        let spent = || format!("resolve took over {}s", RESOLVE_BUDGET.as_secs());
        if self.is_spent() {
            return Err(spent());
        }
        let started = Instant::now();
        match tokio::time::timeout(self.left, step).await {
            Ok(result) => {
                self.left = self.left.saturating_sub(started.elapsed());
                result
            }
            Err(_) => {
                self.left = Duration::ZERO;
                Err(spent())
            }
        }
    }
}

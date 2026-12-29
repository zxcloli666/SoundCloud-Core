use std::sync::Weak;
use std::time::Duration;

use sc_api::{ApiError, pacing};
use sc_net::NetKind;

use crate::fetch::{self, Next, Page};
use crate::keys::ListKey;
use crate::library::{Inner, Library};
use crate::plans::{Paging, Plan};
use crate::query::Load;
use crate::query::land::Job;
use crate::view::{ListError, Trouble};

const REFRESH_PENDING_RETRIES: u32 = 8;
const SEARCH_RETRY_MOST: u64 = 10;

impl Library {
    pub(crate) async fn pull_weak(
        weak: &Weak<Inner>,
        job: &Job,
    ) -> Option<Result<Vec<Page>, ApiError>> {
        let (mut at, count) = match job.load {
            Load::RefreshStation(station) => {
                let library = weak.upgrade().map(Library)?;
                return Some(
                    library
                        .next_home_station(&job.plan, station)
                        .await
                        .map(|p| vec![p]),
                );
            }
            Load::RefreshWave => {
                let library = weak.upgrade().map(Library)?;
                if let Some(result) = library.next_home_wave().await {
                    return Some(result.map(|page| vec![page]));
                }
                (None, 1)
            }
            Load::More => (job.next.clone(), 1),
            Load::First => (None, job.plan.all.unwrap_or(1)),
            Load::Refresh => (None, job.plan.all.unwrap_or(job.pages.max(1))),
        };
        let mut pages = Vec::new();
        while pages.len() < count {
            let page = match Self::page_weak(weak, &job.key, &job.plan, at.as_ref()).await? {
                Ok(page) => page,
                Err(error) => return Some(Err(error)),
            };
            at = page.next.clone();
            pages.push(page);
            if at.is_none() {
                break;
            }
        }
        Some(Ok(pages))
    }

    async fn page_weak(
        weak: &Weak<Inner>,
        key: &ListKey,
        plan: &Plan,
        at: Option<&Next>,
    ) -> Option<Result<Page, ApiError>> {
        if matches!(
            plan.paging,
            Paging::Wave(_) | Paging::Seeds(_) | Paging::Own
        ) {
            let library = weak.upgrade().map(Library)?;
            return Some(library.own_page(key, plan, at).await);
        }
        let api = weak.upgrade()?.api.clone();
        let mut failures = 0;
        loop {
            let error = match fetch::page(&api, key, plan, at).await {
                Ok(page) => return Some(Ok(page)),
                Err(error) => error,
            };
            if weak.strong_count() == 0 {
                return None;
            }
            let wait = if plan.search {
                search_retry(failures, &error)
            } else {
                retry_wait(failures, &error)
            };
            let Some(wait) = wait else {
                return Some(Err(error));
            };
            failures += 1;
            tokio::time::sleep(wait).await;
            if weak.strong_count() == 0 {
                return None;
            }
        }
    }

    pub(crate) async fn page(
        &self,
        key: &ListKey,
        plan: &Plan,
        at: Option<&Next>,
    ) -> Result<Page, ApiError> {
        if matches!(
            plan.paging,
            Paging::Wave(_) | Paging::Seeds(_) | Paging::Own
        ) {
            return self.own_page(key, plan, at).await;
        }
        let mut failures = 0;
        loop {
            let error = match fetch::page(&self.0.api, key, plan, at).await {
                Ok(page) => return Ok(page),
                Err(error) => error,
            };
            let wait = if plan.search {
                search_retry(failures, &error)
            } else {
                retry_wait(failures, &error)
            };
            let Some(wait) = wait else {
                return Err(error);
            };
            failures += 1;
            tokio::time::sleep(wait).await;
        }
    }
}

fn retry_wait(failures: u32, error: &ApiError) -> Option<Duration> {
    if error.refresh_pending() {
        let seconds = error.retry_after().unwrap_or(5).clamp(3, 30);
        return (failures < REFRESH_PENDING_RETRIES).then(|| Duration::from_secs(seconds));
    }
    let retryable = match error {
        ApiError::Net { .. } => true,
        ApiError::Status { status, .. } => *status >= 500 || *status == 408 || *status == 429,
        ApiError::Decode(_) => false,
    };
    (failures < 1 && retryable).then(|| pacing::retry_delay(failures, error, fastrand::f64()))
}

fn search_retry(failures: u32, error: &ApiError) -> Option<Duration> {
    let retryable = match error {
        ApiError::Status { status, .. } => *status == 503 && error.code().is_some(),
        ApiError::Net { kind, .. } => *kind != NetKind::Timeout,
        ApiError::Decode(_) => false,
    };
    let seconds = error.retry_after().unwrap_or(1).min(SEARCH_RETRY_MOST);
    (failures < 1 && retryable).then(|| Duration::from_secs(seconds))
}

pub(crate) fn list_error(error: &ApiError, search: bool) -> ListError {
    ListError {
        status: error.status(),
        code: error.code(),
        message: error.to_string(),
        trouble: search.then(|| trouble_of(error)),
    }
}

fn trouble_of(error: &ApiError) -> Trouble {
    match error {
        ApiError::Net { kind, .. } if *kind == NetKind::Timeout => Trouble::Timeout,
        ApiError::Net { .. } => Trouble::Offline,
        _ => match error.code().as_deref() {
            Some("search_timeout") => Trouble::Timeout,
            Some("search_busy") => Trouble::Busy,
            Some("soundcloud_search_unavailable") => Trouble::Soundcloud,
            Some("soundcloud_search_busy") => Trouble::ScBusy,
            Some("vibe_unavailable") => Trouble::Vibe,
            _ => Trouble::Failed,
        },
    }
}

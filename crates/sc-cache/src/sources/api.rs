use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use sc_net::Hop;
use sc_net::wreq::header;
use url::Url;

use super::failure::http_failure;
use crate::audio::file_len;
use crate::bases::quality_from_url;
use crate::cache::Cache;
use crate::meta::{DownloadSource, PlaybackQuality};
use crate::progress::Reporter;
use crate::write::DownloadError;

const SESSION_NOT_SEEN: &str = "Missing or malformed x-session-id";

pub(crate) struct StreamJob<'a> {
    pub target_dir: &'a Path,
    pub reporter: &'a Reporter,
    pub session: Option<&'a str>,
    pub receiving: &'a AtomicBool,
}

impl Cache {
    pub(crate) async fn download_api(
        &self,
        job: &StreamJob<'_>,
        url: &str,
    ) -> Result<PathBuf, DownloadError> {
        let stream_url = self
            .open_stream_with_retry(url, job.session, job.reporter.urn())
            .await?;
        let hops = self.net.edge().audio_plan(&stream_url);
        self.download_over(job, &hops, quality_from_url(url)).await
    }

    pub(crate) async fn open_stream_with_retry(
        &self,
        url: &str,
        session: Option<&str>,
        urn: &str,
    ) -> Result<String, DownloadError> {
        match self.open_stream(url, session).await {
            Err(DownloadError::Fatal(error)) if error.contains(SESSION_NOT_SEEN) => {
                let current = self.session_token();
                let Some(session) = current.as_deref().or(session) else {
                    return Err(DownloadError::Fatal(error));
                };
                tracing::warn!("[TrackCache] {urn} api did not see the session, asking once more");
                self.open_stream(url, Some(session)).await
            }
            opened => opened,
        }
    }

    pub(crate) async fn download_over(
        &self,
        job: &StreamJob<'_>,
        hops: &[Hop],
        requested: PlaybackQuality,
    ) -> Result<PathBuf, DownloadError> {
        let mut rest = hops;
        loop {
            let continuing = rest.len() < hops.len();
            let (response, at) = self
                .net
                .audio_first_answer(rest, job.session)
                .await
                .map_err(|error| DownloadError::Retryable(format!("request: {error}")))?;
            let hop = &rest[at];
            rest = &rest[at + 1..];
            let status = response.status();
            if continuing && matches!(status.as_u16(), 401 | 403) {
                return Err(DownloadError::Retryable(format!(
                    "ticket refused on the next route ({}), minting again",
                    status.as_u16()
                )));
            }
            if !status.is_success() {
                return Err(http_failure(status, response).await);
            }

            job.receiving.store(true, Ordering::Relaxed);
            let served = response
                .headers()
                .get("x-audio-quality")
                .and_then(|value| value.to_str().ok());
            let quality = served.and_then(PlaybackQuality::parse).unwrap_or(requested);
            let result = self
                .write_response(
                    job.target_dir,
                    job.reporter,
                    response,
                    hop,
                    quality,
                    DownloadSource::Api,
                )
                .await;
            match &result {
                Ok(path) => self.net.edge().note_hop_delivered(hop, file_len(path)),
                Err(DownloadError::Retryable(error)) => {
                    self.net.edge().note_hop(hop, false);
                    if !rest.is_empty() {
                        tracing::warn!(
                            "[TrackCache] {} body via {} broke ({error}), next route",
                            job.reporter.urn(),
                            hop.tier_label()
                        );
                        continue;
                    }
                }
                Err(DownloadError::Fatal(_)) => {}
            }
            return result;
        }
    }

    async fn open_stream(&self, url: &str, session: Option<&str>) -> Result<String, DownloadError> {
        let (response, hop) = self
            .net
            .audio_get_without_redirects(url, session)
            .await
            .map_err(|error| DownloadError::Retryable(format!("ticket: {error}")))?;
        let status = response.status();
        if !status.is_redirection() {
            return Err(http_failure(status, response).await);
        }
        response
            .headers()
            .get(header::LOCATION)
            .and_then(|location| location.to_str().ok())
            .and_then(|location| Url::parse(&hop.url).ok()?.join(location).ok())
            .map(String::from)
            .ok_or_else(|| DownloadError::Retryable("ticket: redirect without location".into()))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::time::Duration;

    use sc_net::{Hop, Tier};

    use super::*;
    use crate::refusal::REFUSAL_TTL;
    use crate::sources::failure::refused_for;
    use crate::testing::{Reply, Server, fixture};

    const FULL: usize = 200 * 1024;
    const URN: &str = "soundcloud:tracks:1";

    fn hop(url: String, tier: Tier) -> Hop {
        Hop {
            url,
            tier,
            origin: "cut.test.invalid".to_string(),
        }
    }

    async fn cut() -> Server {
        Server::start(|_| Reply::audio(FULL).cut_after(16 * 1024)).await
    }

    async fn whole() -> Server {
        Server::start(|_| Reply::audio(FULL)).await
    }

    async fn answering(status: u16, retry_after: Option<&'static str>) -> Server {
        Server::start(move |_| {
            let reply = Reply::status(status);
            match retry_after {
                Some(secs) => reply.header("retry-after", secs),
                None => reply,
            }
        })
        .await
    }

    async fn fetch_over(hops: &[Hop]) -> Result<u64, DownloadError> {
        let rig = fixture("api-over");
        let reporter = Reporter::new(rig.cache.downloads.clone(), URN);
        let receiving = AtomicBool::new(false);
        let job = StreamJob {
            target_dir: rig.dir.path(),
            reporter: &reporter,
            session: None,
            receiving: &receiving,
        };
        let done = rig
            .cache
            .download_over(&job, hops, PlaybackQuality::Sq)
            .await;
        done.map(|path| std::fs::metadata(path).unwrap().len())
    }

    #[tokio::test]
    async fn a_body_cut_on_the_direct_route_is_fetched_again_through_the_next_one() {
        let (broken, healthy) = (cut().await, whole().await);
        let hops = [
            hop(broken.url("/stream"), Tier::Direct),
            hop(healthy.url("/stream"), Tier::Direct),
        ];
        assert_eq!(fetch_over(&hops).await.ok(), Some(FULL as u64));
        assert_eq!(healthy.total(), 1);
    }

    #[tokio::test]
    async fn a_body_that_pauses_mid_way_keeps_its_download_to_the_end() {
        let paused = Server::start(|_| {
            Reply::audio(FULL).stall_after(64 * 1024, Duration::from_millis(400))
        })
        .await;
        let next = whole().await;
        let hops = [
            hop(paused.url("/stream"), Tier::Direct),
            hop(next.url("/stream"), Tier::Direct),
        ];
        assert_eq!(fetch_over(&hops).await.ok(), Some(FULL as u64));
        assert_eq!(paused.total(), 1);
        assert_eq!(next.total(), 0);
    }

    #[tokio::test]
    async fn a_ticket_refused_on_the_next_route_is_minted_again() {
        let (broken, refusing) = (cut().await, answering(401, None).await);
        let hops = [
            hop(broken.url("/stream"), Tier::Direct),
            hop(refusing.url("/stream"), Tier::Direct),
        ];
        assert!(matches!(
            fetch_over(&hops).await,
            Err(DownloadError::Retryable(_))
        ));
    }

    #[tokio::test]
    async fn a_session_the_api_did_not_see_is_sent_once_more() {
        let asked = Arc::new(AtomicUsize::new(0));
        let counted = asked.clone();
        let server = Server::start(move |hit| {
            if hit.path.starts_with("/stream") {
                return Reply::audio(FULL);
            }
            if counted.fetch_add(1, Ordering::SeqCst) == 0 {
                return Reply::json(
                    401,
                    r#"{"message":"Missing or malformed x-session-id header"}"#,
                );
            }
            Reply::redirect("/stream")
        })
        .await;
        let rig = fixture("api-session");
        rig.sign_in(false);
        let reporter = Reporter::new(rig.cache.downloads.clone(), URN);
        let receiving = AtomicBool::new(false);
        let job = StreamJob {
            target_dir: rig.dir.path(),
            reporter: &reporter,
            session: Some("5b0c3a4e-3f0e-4a8e-9f3e-0c1d2e3f4a5b"),
            receiving: &receiving,
        };
        let done = rig.cache.download_api(&job, &server.url("/ticket")).await;
        assert!(done.is_ok());
        assert_eq!(asked.load(Ordering::SeqCst), 2);
        let sessions: Vec<Option<String>> = server
            .hits()
            .into_iter()
            .filter(|hit| hit.path == "/ticket")
            .map(|hit| {
                hit.headers
                    .into_iter()
                    .find(|(name, _)| name == "x-session-id")
                    .map(|(_, value)| value)
            })
            .collect();
        assert_eq!(
            sessions,
            [
                Some("5b0c3a4e-3f0e-4a8e-9f3e-0c1d2e3f4a5b".to_string()),
                Some("session-token".to_string()),
            ]
        );
    }

    #[tokio::test]
    async fn only_a_403_from_the_server_reads_as_a_refused_tier() {
        let forbidding = answering(403, None).await;
        let refused = match fetch_over(&[hop(forbidding.url("/stream"), Tier::Direct)]).await {
            Err(DownloadError::Fatal(error)) => error,
            _ => panic!("a 403 must be fatal"),
        };
        assert_eq!(refused_for(&refused), Some(REFUSAL_TTL), "{refused}");

        let (broken, refusing) = (cut().await, answering(401, None).await);
        let hops = [
            hop(broken.url("/stream"), Tier::Direct),
            hop(refusing.url("/stream"), Tier::Direct),
        ];
        let Err(DownloadError::Retryable(minted)) = fetch_over(&hops).await else {
            panic!("a ticket refused on the next route is retried");
        };
        assert_eq!(refused_for(&minted), None, "{minted}");
    }

    #[tokio::test]
    async fn a_busy_429_refuses_the_tier_for_its_retry_after() {
        let busy = answering(429, Some("90")).await;
        let busy_for = match fetch_over(&[hop(busy.url("/stream"), Tier::Direct)]).await {
            Err(DownloadError::Fatal(error)) => error,
            _ => panic!("a 429 with retry-after is not retried at once"),
        };
        assert_eq!(
            refused_for(&busy_for),
            Some(Duration::from_secs(90)),
            "{busy_for}"
        );

        let bare = answering(429, None).await;
        let Err(DownloadError::Retryable(bare)) =
            fetch_over(&[hop(bare.url("/stream"), Tier::Direct)]).await
        else {
            panic!("a 429 without retry-after is retried");
        };
        assert_eq!(refused_for(&bare), None, "{bare}");
    }
}

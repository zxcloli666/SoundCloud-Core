use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use futures_util::future::{BoxFuture, FutureExt, select_all};
use tokio::sync::OnceCell;

use crate::audio::file_len;
use crate::bases::tier_url;
use crate::cache::Cache;
use crate::meta::{DownloadSource, PlaybackQuality};
use crate::progress::Reporter;
use crate::sources::api::StreamJob;
use crate::sources::direct::{Candidate, consume_at, fetch_candidates};
use crate::sources::failure::{Miss, refused_by_both, refused_for};
use crate::write::DownloadError;

const RETRY_DELAY: Duration = Duration::from_millis(600);

pub(crate) struct RaceJob<'a> {
    pub target_dir: &'a Path,
    pub reporter: &'a Reporter,
    pub session_id: Option<&'a str>,
    pub quality: PlaybackQuality,
    pub start: Instant,
    pub receiving: &'a AtomicBool,
    pub candidates: &'a OnceCell<Vec<Candidate>>,
}

impl Cache {
    pub(crate) async fn try_anon(
        &self,
        target_dir: &Path,
        reporter: &Reporter,
        start: Instant,
    ) -> Result<Option<PathBuf>, String> {
        let urn = reporter.urn();
        let progress = reporter.fraction(DownloadSource::Anon);
        let data = match self.anon.get_stream(urn, &progress).await {
            Ok(Some(data)) => data,
            Ok(None) => {
                tracing::info!("[TrackCache] anon: no usable transcoding for {urn}");
                return Ok(None);
            }
            Err(error) => {
                tracing::warn!("[TrackCache] anon failed for {urn}: {error}");
                return Err(error);
            }
        };
        tracing::info!("[TrackCache] {urn} anon (SC api v2)");
        let written = self
            .write_bytes(
                target_dir,
                urn,
                &data,
                PlaybackQuality::Sq,
                DownloadSource::Anon,
            )
            .await;
        match written {
            Ok(path) => {
                tracing::info!(
                    "[TrackCache] downloaded {urn} via anon, {} KB in {}ms",
                    file_len(&path) / 1024,
                    start.elapsed().as_millis()
                );
                Ok(Some(path))
            }
            Err(DownloadError::Fatal(error) | DownloadError::Retryable(error)) => {
                tracing::error!("[TrackCache] anon write failed for {urn}: {error}");
                Ok(None)
            }
        }
    }

    async fn try_direct(
        &self,
        job: &RaceJob<'_>,
        download_urls: &[String],
    ) -> Result<PathBuf, Miss> {
        let urn = job.reporter.urn();
        if download_urls.is_empty() {
            return Err(Miss::unasked("no download_urls"));
        }
        let candidates = job
            .candidates
            .get_or_try_init(|| fetch_candidates(&self.net, download_urls, job.session_id))
            .await?;
        tracing::info!(
            "[TrackCache] direct: {urn} at {} from {} candidate(s)",
            job.quality.label(),
            candidates.len()
        );
        let progress = job.reporter.fraction(DownloadSource::Direct);
        let result = consume_at(
            &self.net,
            self.decryptor.as_deref(),
            candidates,
            job.quality,
            job.receiving,
            &progress,
        )
        .await
        .ok_or_else(|| format!("direct: nothing at {}", job.quality.label()))?;
        let written = self
            .write_bytes(
                job.target_dir,
                urn,
                &result.data,
                result.quality,
                DownloadSource::Direct,
            )
            .await;
        match written {
            Ok(path) => {
                tracing::info!(
                    "[TrackCache] downloaded {urn} via direct, {} KB in {}ms",
                    file_len(&path) / 1024,
                    job.start.elapsed().as_millis()
                );
                Ok(path)
            }
            Err(DownloadError::Fatal(error) | DownloadError::Retryable(error)) => {
                tracing::error!("[TrackCache] direct write failed for {urn}: {error}");
                Err(error.into())
            }
        }
    }

    async fn try_api(&self, job: &RaceJob<'_>, urls: &[String]) -> Result<PathBuf, Miss> {
        let urn = job.reporter.urn();
        if urls.is_empty() {
            return Err(Miss::unasked("no /stream URLs"));
        }
        let mut pending: Vec<BoxFuture<'_, (usize, Result<PathBuf, String>)>> = urls
            .iter()
            .enumerate()
            .map(|(index, url)| {
                let url = tier_url(url, job.quality);
                tracing::info!("[TrackCache] trying URL #{} for {urn} - {url}", index + 1);
                async move { (index, self.download_api_with_retries(job, &url).await) }.boxed()
            })
            .collect();
        let mut last_err = String::from("api: all URLs failed");
        let mut refused = Some(Duration::ZERO);
        while !pending.is_empty() {
            let ((index, result), _, remaining) = select_all(pending).await;
            pending = remaining;
            match result {
                Ok(path) => {
                    tracing::info!(
                        "[TrackCache] downloaded {urn} via api, {} KB in {}ms",
                        file_len(&path) / 1024,
                        job.start.elapsed().as_millis()
                    );
                    return Ok(path);
                }
                Err(error) => {
                    tracing::warn!("[TrackCache] {urn} URL #{} failed: {error}", index + 1);
                    refused = refused_by_both(refused, refused_for(&error));
                    last_err = error;
                }
            }
        }
        Err(Miss {
            err: last_err,
            refused,
        })
    }

    pub(crate) async fn race_direct_and_api(
        &self,
        job: &RaceJob<'_>,
        download_urls: &[String],
        urls: &[String],
    ) -> Result<PathBuf, String> {
        let direct_fut = self.try_direct(job, download_urls);
        let api_fut = self.try_api(job, urls);
        tokio::pin!(direct_fut);
        tokio::pin!(api_fut);
        let mut direct_miss: Option<Miss> = None;
        let mut api_miss: Option<Miss> = None;
        loop {
            tokio::select! {
                res = &mut direct_fut, if direct_miss.is_none() => match res {
                    Ok(path) => return Ok(path),
                    Err(miss) => direct_miss = Some(miss),
                },
                res = &mut api_fut, if api_miss.is_none() => match res {
                    Ok(path) => return Ok(path),
                    Err(miss) => api_miss = Some(miss),
                },
            }
            if let (Some(direct), Some(api)) = (&direct_miss, &api_miss) {
                if let Some(hold) = refused_by_both(direct.refused, api.refused) {
                    self.note_refused(job.quality, job.session_id, hold);
                }
                return Err(format!("direct: {}; api: {}", direct.err, api.err));
            }
        }
    }

    async fn download_api_with_retries(
        &self,
        job: &RaceJob<'_>,
        url: &str,
    ) -> Result<PathBuf, String> {
        let stream = StreamJob {
            target_dir: job.target_dir,
            reporter: job.reporter,
            session: job.session_id,
            receiving: job.receiving,
        };
        let mut attempt = 0;
        loop {
            match self.download_api(&stream, url).await {
                Ok(path) => return Ok(path),
                Err(DownloadError::Fatal(error)) => return Err(error),
                Err(DownloadError::Retryable(error)) if attempt == 1 => return Err(error),
                Err(DownloadError::Retryable(error)) => {
                    attempt += 1;
                    tracing::warn!(
                        "[TrackCache] retry #{attempt} for {}: {error}",
                        job.reporter.urn()
                    );
                    tokio::time::sleep(RETRY_DELAY).await;
                }
            }
        }
    }
}

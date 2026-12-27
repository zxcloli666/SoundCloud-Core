use std::future::Future;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use tokio::sync::OnceCell;

use super::state::{AudioReel, ReelInit};
use super::stream::AudioStream;
use crate::cache::Cache;
use crate::fsops::temp_file_path;
use crate::ladder::{HQ_ANON_BACKUP, download_urls_at, upper_tiers};
use crate::meta::{DownloadSource, PlaybackQuality};
use crate::names::urn_to_filename;
use crate::progress::Reporter;
use crate::sources::direct::Candidate;
use crate::sources::failure::{Miss, refused_by_both};

pub(crate) struct LiveLadder<'a> {
    pub target_dir: &'a Path,
    pub reporter: &'a Reporter,
    pub urls: &'a [String],
    pub download_urls: &'a [String],
    pub storage_urls: &'a [String],
    pub session_id: Option<&'a str>,
    pub wanted: PlaybackQuality,
    pub stored: PlaybackQuality,
    pub expected_duration_ms: Option<u64>,
    pub liked: bool,
    pub candidates: [OnceCell<Vec<Candidate>>; 3],
    pub receiving: Arc<AtomicBool>,
}

impl LiveLadder<'_> {
    pub(crate) fn candidates_at(&self, tier: PlaybackQuality) -> &OnceCell<Vec<Candidate>> {
        &self.candidates[usize::from(tier.rank())]
    }
}

impl Cache {
    pub(crate) async fn climb_live(&self, ladder: &LiveLadder<'_>) -> Result<AudioStream, String> {
        let tiers = upper_tiers(ladder.wanted, PlaybackQuality::Sq);
        let storage_in_upper = tiers.iter().any(|tier| ladder.stored.rank() >= tier.rank());
        let upper = self.climb_upper_live(ladder, &tiers);
        let lower = self.climb_sq_live(ladder, !storage_in_upper);
        if tiers.is_empty() {
            return lower.await;
        }
        self.with_backup_live(ladder, upper, lower).await
    }

    pub(crate) fn make_reel(
        &self,
        ladder: &LiveLadder<'_>,
        quality: PlaybackQuality,
        source: DownloadSource,
    ) -> Arc<AudioReel> {
        let urn = ladder.reporter.urn();
        AudioReel::new(ReelInit {
            urn: urn.to_string(),
            part_path: temp_file_path(ladder.target_dir, urn),
            target_path: ladder.target_dir.join(urn_to_filename(urn)),
            quality,
            source,
            expected_duration_ms: ladder.expected_duration_ms,
            liked: ladder.liked,
            cache: self.downgrade(),
            runtime: tokio::runtime::Handle::current(),
        })
    }

    async fn climb_upper_live(
        &self,
        ladder: &LiveLadder<'_>,
        tiers: &[PlaybackQuality],
    ) -> Result<AudioStream, String> {
        let mut storage_tried = false;
        let mut last_err = String::from("no tier above sq asked");
        for &tier in tiers {
            if !storage_tried && ladder.stored.rank() >= tier.rank() {
                storage_tried = true;
                if let Some(stream) = self.open_storage_live(ladder).await {
                    return Ok(stream);
                }
            }
            if self.refuses(tier, ladder.session_id) {
                last_err = format!("{}: refused", tier.label());
                continue;
            }
            match self.streaming_at_live(ladder, tier).await {
                Ok(stream) => return Ok(stream),
                Err(err) => last_err = format!("{}: {err}", tier.label()),
            }
        }
        Err(last_err)
    }

    async fn climb_sq_live(
        &self,
        ladder: &LiveLadder<'_>,
        with_storage: bool,
    ) -> Result<AudioStream, String> {
        let mut anon_err = None;
        match self.try_anon_live(ladder).await {
            Ok(Some(stream)) => return Ok(stream),
            Ok(None) => {}
            Err(err) => anon_err = Some(format!("anon: {err}")),
        }
        if with_storage && let Some(stream) = self.open_storage_live(ladder).await {
            return Ok(stream);
        }
        self.streaming_at_live(ladder, PlaybackQuality::Sq)
            .await
            .map_err(|err| match anon_err {
                Some(anon) => format!("{anon}; {err}"),
                None => err,
            })
    }

    async fn with_backup_live(
        &self,
        ladder: &LiveLadder<'_>,
        primary: impl Future<Output = Result<AudioStream, String>>,
        backup: impl Future<Output = Result<AudioStream, String>>,
    ) -> Result<AudioStream, String> {
        tokio::pin!(primary);
        tokio::pin!(backup);
        let finished = tokio::select! {
            res = &mut primary => Some(res),
            () = tokio::time::sleep(HQ_ANON_BACKUP) => None,
        };
        match finished {
            Some(Ok(stream)) => Ok(stream),
            Some(Err(_)) => backup.await,
            None if ladder.receiving.load(Ordering::Relaxed) => match primary.await {
                Ok(stream) => Ok(stream),
                Err(_) => backup.await,
            },
            None => {
                self.net.edge().note_media_silent();
                tokio::select! {
                    res = &mut primary => match res {
                        Ok(stream) => Ok(stream),
                        Err(_) => backup.await,
                    },
                    res = &mut backup => match res {
                        Ok(stream) => Ok(stream),
                        Err(err) => primary.await.map_err(|_| err),
                    },
                }
            }
        }
    }

    async fn streaming_at_live(
        &self,
        ladder: &LiveLadder<'_>,
        tier: PlaybackQuality,
    ) -> Result<AudioStream, String> {
        let download_urls = download_urls_at(ladder.download_urls, tier);
        if download_urls.is_empty() && ladder.urls.is_empty() {
            return Err("no stream URLs provided".into());
        }
        let direct_fut = self.try_direct_live(ladder, tier, &download_urls);
        let api_fut = self.try_api_live(ladder, tier);
        tokio::pin!(direct_fut);
        tokio::pin!(api_fut);
        let mut direct_miss: Option<Miss> = None;
        let mut api_miss: Option<Miss> = None;
        loop {
            tokio::select! {
                res = &mut direct_fut, if direct_miss.is_none() => match res {
                    Ok(stream) => return Ok(stream),
                    Err(miss) => direct_miss = Some(miss),
                },
                res = &mut api_fut, if api_miss.is_none() => match res {
                    Ok(stream) => return Ok(stream),
                    Err(miss) => api_miss = Some(miss),
                },
            }
            if let (Some(direct), Some(api)) = (&direct_miss, &api_miss) {
                if let Some(hold) = refused_by_both(direct.refused, api.refused) {
                    self.note_refused(tier, ladder.session_id, hold);
                }
                return Err(format!("direct: {}; api: {}", direct.err, api.err));
            }
        }
    }
}

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use crate::covers::{has_real_cover_file, remove_covers, store_cover};
use crate::fs::{FileStat, LocalFs, file_name_of, path_key};
use crate::local::Local;
use crate::scan::{ScanLimits, collect, track_id_for_path};
use crate::stored::StoredTrack;
use crate::tags;
use crate::types::{
    LocalFailReason, LocalImportFailure, LocalImportSkip, LocalScanProgress, LocalSkipReason,
};

const PROGRESS_EVERY: usize = 20;

pub(crate) struct ScanContext {
    pub covers_dir: PathBuf,
    pub cover_lock: Arc<Mutex<()>>,
    pub limits: ScanLimits,
    pub excluded_keys: HashSet<String>,
    pub existing_by_path: HashMap<String, StoredTrack>,
    pub reporter: Local,
}

pub(crate) struct Scanned {
    pub tracks: Vec<StoredTrack>,
    pub folders: Vec<String>,
    pub explicit_paths: Vec<String>,
    pub skipped: Vec<LocalImportSkip>,
    pub skipped_total: usize,
    pub failed: Vec<LocalImportFailure>,
    pub failed_total: usize,
}

pub(crate) fn run_scan(fs: &dyn LocalFs, roots: &[PathBuf], ctx: &ScanContext) -> Scanned {
    let mut collected = collect(fs, roots, ctx.limits);
    let files = std::mem::take(&mut collected.files);
    let explicit_set: HashSet<String> = collected
        .explicit_paths
        .iter()
        .map(|p| path_key(p))
        .collect();
    let total = files.len();
    ctx.reporter
        .set_scanning(Some(LocalScanProgress { done: 0, total }));

    let mut tracks = Vec::with_capacity(total);
    for (index, file) in files.iter().enumerate() {
        let pkey = path_key(&file.to_string_lossy());
        if !explicit_set.contains(&pkey) && ctx.excluded_keys.contains(&pkey) {
            collected.note_skip(file, LocalSkipReason::Excluded);
        } else {
            match scan_one(fs, file, &pkey, ctx) {
                Ok(track) => tracks.push(track),
                Err(reason) => collected.note_fail(file, reason),
            }
        }
        let done = index + 1;
        if done % PROGRESS_EVERY == 0 || done == total {
            ctx.reporter
                .set_scanning(Some(LocalScanProgress { done, total }));
        }
    }

    Scanned {
        tracks,
        folders: collected.folders,
        explicit_paths: collected.explicit_paths,
        skipped: collected.skipped,
        skipped_total: collected.skipped_total,
        failed: collected.failed,
        failed_total: collected.failed_total,
    }
}

fn scan_one(
    fs: &dyn LocalFs,
    file: &Path,
    pkey: &str,
    ctx: &ScanContext,
) -> Result<StoredTrack, LocalFailReason> {
    let stat = fs.stat(file).map_err(|_| LocalFailReason::Unreadable)?;
    let existing = ctx.existing_by_path.get(pkey);
    if let Some(prev) = existing
        && prev.bytes == stat.bytes
        && prev.modified_at == stat.modified_at
        && prev
            .cover
            .as_deref()
            .is_none_or(|name| has_real_cover_file(&ctx.covers_dir, name))
    {
        return Ok(prev.clone());
    }
    describe(fs, file, stat, existing.map(|t| t.id.as_str()), ctx)
}

fn describe(
    fs: &dyn LocalFs,
    path: &Path,
    stat: FileStat,
    existing_id: Option<&str>,
    ctx: &ScanContext,
) -> Result<StoredTrack, LocalFailReason> {
    let tags = tags::read(fs, path)?;
    let id = existing_id
        .map(str::to_string)
        .unwrap_or_else(|| track_id_for_path(path));
    let cover = {
        let _cover = ctx
            .cover_lock
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        ctx.reporter.lock().bump_cover_rev(&id);
        match &tags.cover {
            Some(cover) => store_cover(&ctx.covers_dir, &id, cover),
            None => {
                remove_covers(&ctx.covers_dir, &id);
                None
            }
        }
    };
    let title = tags.title.unwrap_or_else(|| {
        path.file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| file_name_of(&path.to_string_lossy()))
    });

    Ok(StoredTrack {
        id,
        path: path.to_string_lossy().into_owned(),
        title,
        artist: tags.artist,
        album: tags.album,
        album_artist: tags.album_artist,
        genre: tags.genre,
        year: tags.year,
        track_number: tags.track_number,
        duration_ms: tags.duration_ms,
        cover,
        bytes: stat.bytes,
        modified_at: stat.modified_at,
        added_at: 0,
    })
}

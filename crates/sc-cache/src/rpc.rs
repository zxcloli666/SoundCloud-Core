use std::path::Path;

use sc_app::{App, Builder};
use sc_model::{Track, canonical_track_urn};
use sc_rpc::RpcError;
use serde::Deserialize;
use ts_rs::TS;

use crate::blocking::blocking;
use crate::cache::Cache;
use crate::numbering::renumber;
use crate::offline::{CollectionMeta, Place};
use crate::request::{Entry, Priority};
use crate::types::{
    BulkPhase, CacheInventoryEntry, ExportFormat, ExportOutcome, ExportTags, TrackCacheEntry,
    TranscodeStatus,
};

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct UrnArgs {
    pub urn: String,
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct UrnsArgs {
    pub urns: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct EnsureArgs {
    #[serde(flatten)]
    #[ts(flatten)]
    pub entry: Entry,
    #[serde(default)]
    pub background: bool,
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct SaveOfflineArgs {
    #[serde(flatten)]
    #[ts(flatten)]
    pub entry: Entry,
    #[serde(default)]
    pub refetch: bool,
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct ExportArgs {
    #[serde(flatten)]
    #[ts(flatten)]
    pub entry: Entry,
    pub dest_path: String,
    pub cover_url: Option<String>,
    pub format: Option<ExportFormat>,
    pub tags: Option<ExportTags>,
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct ExportDirArgs {
    #[serde(flatten)]
    #[ts(flatten)]
    pub entry: Entry,
    pub dir: String,
    pub file_name: String,
    pub cover_url: Option<String>,
    pub format: ExportFormat,
    #[serde(default)]
    pub tags: ExportTags,
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct RenumberArgs {
    pub dir: String,
    pub names: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct CoverArgs {
    pub urls: Vec<String>,
    pub dest_path: String,
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct PreloadArgs {
    pub entries: Vec<Entry>,
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct LimitArgs {
    #[ts(type = "number")]
    pub limit_mb: u64,
}

#[derive(Clone, Debug, Default, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(rename_all = "camelCase")]
pub struct PurgeArgs {
    pub keep_urn: Option<String>,
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct BulkStartArgs {
    pub scope: String,
    pub entries: Vec<Entry>,
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct VisibleArgs {
    pub visible: bool,
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct TracksArgs {
    pub tracks: Vec<Track>,
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct LikedTracksArgs {
    pub tracks: Vec<Track>,
    pub complete: bool,
    #[serde(default)]
    pub confirmed_empty: bool,
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct LikedUrnArgs {
    pub urn: String,
    pub track: Option<Track>,
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct PlaceArgs {
    pub urn: String,
    pub place: Place,
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct CollectionArgs {
    pub scope: String,
    pub meta: CollectionMeta,
    pub tracks: Vec<Track>,
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct ScopeArgs {
    pub scope: String,
}

pub(crate) fn register_methods(app: &mut Builder) {
    app.method("cache.ensure", ensure)
        .method("cache.upgrade", upgrade)
        .method("cache.save_offline", save_offline)
        .method("cache.export", export)
        .method("cache.export_to_dir", export_to_dir)
        .method("cache.export_renumber", export_renumber)
        .method("cache.cover_save", cover_save)
        .method("cache.pinned", pinned)
        .method("cache.mark_played", mark_played)
        .method("cache.is_cached", is_cached)
        .method("cache.info", info)
        .method("cache.path", path)
        .method("cache.preload", preload)
        .method("cache.size", size)
        .method("cache.liked_size", liked_size)
        .method("cache.clear", clear)
        .method("cache.remove", remove)
        .method("cache.demote_liked", demote_liked)
        .method("cache.clear_liked", clear_liked)
        .method("cache.list", list)
        .method("cache.inventory", inventory)
        .method("cache.enforce_limit", enforce_limit)
        .method("cache.purge_played", purge_played)
        .method("cache.bulk_start", bulk_start)
        .method("cache.bulk_status", bulk_status)
        .method("cache.bulk_cancel", bulk_cancel)
        .method("cache.transcode_status", transcode_status)
        .method("cache.mp3_supported", mp3_supported)
        .method("cache.set_visible", set_visible)
        .method("cache.offline_remember_tracks", offline_remember_tracks)
        .method("cache.offline_remember_liked", offline_remember_liked)
        .method(
            "cache.offline_remember_liked_urn",
            offline_remember_liked_urn,
        )
        .method("cache.offline_place_liked", offline_place_liked)
        .method("cache.offline_forget_liked", offline_forget_liked)
        .method("cache.offline_tracks", offline_tracks)
        .method("cache.offline_liked_tracks", offline_liked_tracks)
        .method("cache.offline_save_order", offline_save_order)
        .method(
            "cache.offline_remember_collection",
            offline_remember_collection,
        )
        .method("cache.offline_forget_collection", offline_forget_collection)
        .method("cache.offline_kept", offline_kept);
}

fn track_urn(raw: &str) -> Result<String, RpcError> {
    canonical_track_urn(raw)
        .ok_or_else(|| RpcError::new("invalid_urn", format!("invalid track urn: {raw}")))
}

fn failed(message: String) -> RpcError {
    RpcError::new("cache", message)
}

fn request_of(
    cache: &Cache,
    entry: &Entry,
    priority: Priority,
    liked: bool,
) -> Result<crate::request::Request, RpcError> {
    let urn = track_urn(&entry.urn)?;
    Ok(cache.request_for(&urn, &entry.ask, priority, liked))
}

async fn ensure(app: App, args: EnsureArgs) -> Result<TrackCacheEntry, RpcError> {
    let cache = app.state::<Cache>();
    let priority = if args.background {
        Priority::Background
    } else {
        Priority::Playback
    };
    let request = request_of(cache, &args.entry, priority, false)?;
    cache.ensure_cached(request).await.map_err(failed)
}

async fn upgrade(app: App, args: EnsureArgs) -> Result<bool, RpcError> {
    let cache = app.state::<Cache>();
    let request = request_of(cache, &args.entry, Priority::Background, false)?;
    Ok(cache.upgrade_cached(&request).await)
}

async fn save_offline(app: App, args: SaveOfflineArgs) -> Result<TrackCacheEntry, RpcError> {
    let cache = app.state::<Cache>();
    let request = request_of(cache, &args.entry, Priority::Playback, true)?;
    cache
        .save_offline(request, args.refetch)
        .await
        .map_err(failed)
}

async fn export(app: App, args: ExportArgs) -> Result<String, RpcError> {
    let cache = app.state::<Cache>();
    let request = request_of(cache, &args.entry, Priority::Playback, false)?;
    cache
        .export_track(
            request,
            Path::new(&args.dest_path),
            args.cover_url,
            args.format.unwrap_or(ExportFormat::M4a),
            &args.tags.unwrap_or_default(),
        )
        .await
        .map_err(failed)?;
    Ok(args.dest_path)
}

async fn export_to_dir(app: App, args: ExportDirArgs) -> Result<ExportOutcome, RpcError> {
    let cache = app.state::<Cache>();
    let request = request_of(cache, &args.entry, Priority::Playback, false)?;
    cache
        .export_to_dir(
            request,
            Path::new(&args.dir),
            &args.file_name,
            args.cover_url,
            args.format,
            &args.tags,
        )
        .await
        .map_err(failed)
}

async fn export_renumber(_app: App, args: RenumberArgs) -> Result<(), RpcError> {
    blocking(move || renumber(Path::new(&args.dir), &args.names))
        .await
        .map_err(failed)
}

async fn cover_save(app: App, args: CoverArgs) -> Result<(), RpcError> {
    app.state::<Cache>()
        .save_cover(&args.urls, Path::new(&args.dest_path))
        .await
        .map_err(failed)
}

async fn pinned(app: App, args: UrnsArgs) -> Result<Vec<String>, RpcError> {
    let cache = app.state::<Cache>();
    Ok(args
        .urns
        .into_iter()
        .filter(|urn| canonical_track_urn(urn).is_some_and(|urn| cache.is_pinned(&urn)))
        .collect())
}

async fn mark_played(app: App, args: UrnArgs) -> Result<(), RpcError> {
    if let Some(urn) = canonical_track_urn(&args.urn) {
        app.state::<Cache>().mark_played(&urn);
    }
    Ok(())
}

async fn is_cached(app: App, args: UrnArgs) -> Result<bool, RpcError> {
    Ok(canonical_track_urn(&args.urn).is_some_and(|urn| app.state::<Cache>().is_cached(&urn)))
}

async fn info(app: App, args: UrnArgs) -> Result<Option<TrackCacheEntry>, RpcError> {
    Ok(canonical_track_urn(&args.urn).and_then(|urn| app.state::<Cache>().get_cache_entry(&urn)))
}

async fn path(app: App, args: UrnArgs) -> Result<Option<String>, RpcError> {
    Ok(canonical_track_urn(&args.urn).and_then(|urn| app.state::<Cache>().get_cache_path(&urn)))
}

async fn preload(app: App, args: PreloadArgs) -> Result<(), RpcError> {
    let cache = app.state::<Cache>();
    let mut queued = 0u32;
    for entry in args.entries {
        let Some(urn) = canonical_track_urn(&entry.urn) else {
            continue;
        };
        if cache.is_cached(&urn) {
            continue;
        }
        let Some(permit) = cache.try_acquire_preload_slot() else {
            continue;
        };
        queued += 1;
        let request = cache.request_for(&urn, &entry.ask, Priority::Background, false);
        let cache = cache.clone();
        tokio::spawn(async move {
            let _permit = permit;
            tracing::info!("[TrackCache] preloading {urn}");
            if let Err(error) = cache.ensure_cached(request).await {
                tracing::warn!("[TrackCache] preload {urn}: {error}");
            }
        });
    }
    if queued > 0 {
        tracing::info!("[TrackCache] queued {queued} preloads");
    }
    Ok(())
}

async fn size(app: App, _: ()) -> Result<u64, RpcError> {
    let cache = app.state::<Cache>().clone();
    blocking(move || cache.cache_size()).await.map_err(failed)
}

async fn liked_size(app: App, _: ()) -> Result<u64, RpcError> {
    let cache = app.state::<Cache>().clone();
    blocking(move || cache.liked_cache_size())
        .await
        .map_err(failed)
}

async fn clear(app: App, _: ()) -> Result<(), RpcError> {
    let cache = app.state::<Cache>().clone();
    blocking(move || cache.clear_cache()).await.map_err(failed)
}

async fn remove(app: App, args: UrnArgs) -> Result<bool, RpcError> {
    Ok(canonical_track_urn(&args.urn).is_some_and(|urn| app.state::<Cache>().remove_cached(&urn)))
}

async fn demote_liked(app: App, args: UrnArgs) -> Result<bool, RpcError> {
    let Some(urn) = canonical_track_urn(&args.urn) else {
        return Ok(false);
    };
    let cache = app.state::<Cache>().clone();
    blocking(move || cache.demote_from_liked(&urn))
        .await
        .map_err(failed)
}

async fn clear_liked(app: App, _: ()) -> Result<(), RpcError> {
    let cache = app.state::<Cache>().clone();
    blocking(move || cache.clear_liked_cache())
        .await
        .map_err(failed)
}

async fn list(app: App, _: ()) -> Result<Vec<String>, RpcError> {
    let cache = app.state::<Cache>().clone();
    blocking(move || cache.list_cached_urns())
        .await
        .map_err(failed)
}

async fn inventory(app: App, _: ()) -> Result<Vec<CacheInventoryEntry>, RpcError> {
    let cache = app.state::<Cache>().clone();
    blocking(move || cache.cache_inventory())
        .await
        .map_err(failed)
}

async fn enforce_limit(app: App, args: LimitArgs) -> Result<(), RpcError> {
    let cache = app.state::<Cache>().clone();
    blocking(move || cache.enforce_limit(args.limit_mb))
        .await
        .map_err(failed)
}

async fn purge_played(app: App, args: Option<PurgeArgs>) -> Result<u32, RpcError> {
    let keep = args
        .and_then(|args| args.keep_urn)
        .and_then(|urn| canonical_track_urn(&urn));
    let cache = app.state::<Cache>().clone();
    blocking(move || cache.purge_played(keep.as_deref()))
        .await
        .map_err(failed)
}

async fn bulk_start(app: App, args: BulkStartArgs) -> Result<(), RpcError> {
    let cache = app.state::<Cache>().clone();
    let entries: Vec<Entry> = args
        .entries
        .into_iter()
        .filter_map(|mut entry| {
            entry.urn = canonical_track_urn(&entry.urn)?;
            Some(entry)
        })
        .collect();
    cache
        .begin_bulk_cache(args.scope, entries.len() as u32)
        .map_err(|busy| RpcError::new("busy", busy))?;
    tokio::spawn(async move {
        cache.run_bulk_cache(entries).await;
    });
    Ok(())
}

async fn bulk_status(app: App, _: ()) -> Result<Option<crate::types::BulkProgress>, RpcError> {
    Ok(app
        .state::<Cache>()
        .bulk_cache_status()
        .map(|status| crate::types::BulkProgress::of(BulkPhase::Progress, &status)))
}

async fn bulk_cancel(app: App, _: ()) -> Result<(), RpcError> {
    app.state::<Cache>().cancel_bulk_cache();
    Ok(())
}

async fn transcode_status(app: App, _: ()) -> Result<TranscodeStatus, RpcError> {
    Ok(app.state::<Cache>().transcode_status())
}

async fn mp3_supported(app: App, _: ()) -> Result<bool, RpcError> {
    Ok(app.state::<Cache>().mp3_supported().await)
}

async fn set_visible(app: App, args: VisibleArgs) -> Result<(), RpcError> {
    app.state::<Cache>().visible.send_replace(args.visible);
    Ok(())
}

async fn offline_remember_tracks(app: App, args: TracksArgs) -> Result<(), RpcError> {
    app.state::<Cache>().offline.remember_tracks(args.tracks);
    Ok(())
}

async fn offline_remember_liked(app: App, args: LikedTracksArgs) -> Result<(), RpcError> {
    app.state::<Cache>().offline.remember_liked_tracks(
        args.tracks,
        args.complete,
        args.confirmed_empty,
    );
    Ok(())
}

async fn offline_remember_liked_urn(app: App, args: LikedUrnArgs) -> Result<(), RpcError> {
    app.state::<Cache>()
        .offline
        .remember_liked_urn(&args.urn, args.track);
    Ok(())
}

async fn offline_place_liked(app: App, args: PlaceArgs) -> Result<(), RpcError> {
    app.state::<Cache>()
        .offline
        .place_liked_urn(&args.urn, &args.place);
    Ok(())
}

async fn offline_forget_liked(app: App, args: UrnArgs) -> Result<(), RpcError> {
    app.state::<Cache>().offline.forget_liked_urn(&args.urn);
    Ok(())
}

async fn offline_tracks(app: App, args: UrnsArgs) -> Result<Vec<Track>, RpcError> {
    Ok(app.state::<Cache>().offline.tracks_of(&args.urns))
}

async fn offline_liked_tracks(app: App, _: ()) -> Result<Vec<Track>, RpcError> {
    Ok(app.state::<Cache>().offline.liked_tracks())
}

async fn offline_save_order(app: App, args: UrnsArgs) -> Result<(), RpcError> {
    app.state::<Cache>().offline.save_cache_order(args.urns);
    Ok(())
}

async fn offline_remember_collection(app: App, args: CollectionArgs) -> Result<(), RpcError> {
    app.state::<Cache>()
        .offline
        .remember_collection(&args.scope, args.meta, args.tracks);
    Ok(())
}

async fn offline_forget_collection(app: App, args: ScopeArgs) -> Result<Vec<String>, RpcError> {
    Ok(app.state::<Cache>().offline.forget_collection(&args.scope))
}

async fn offline_kept(app: App, _: ()) -> Result<Vec<String>, RpcError> {
    Ok(app.state::<Cache>().offline.kept_urns())
}

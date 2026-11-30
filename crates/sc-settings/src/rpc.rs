use sc_app::{App, Builder};
use sc_rpc::RpcError;
use serde::Deserialize;
use ts_rs::TS;

use crate::SettingsHandle;
use crate::eq::{apply_preset, delete_custom_preset, save_custom_preset, set_band};
use crate::normalize::normalize;
use crate::patch::{ResetArgs, SettingsPatch, apply_patch, apply_reset};
use crate::types::{EqCustomPreset, Settings, TrackSort, VideoKind};

#[derive(Debug, Clone, PartialEq, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub(crate) struct SetEqBandArgs {
    pub index: usize,
    pub gain: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub(crate) struct ApplyEqPresetArgs {
    pub id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub(crate) struct SaveEqCustomPresetArgs {
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub(crate) struct DeleteEqCustomPresetArgs {
    pub id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub(crate) struct SetVideoKindOnArgs {
    pub kind: VideoKind,
    pub on: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub(crate) struct SetPlaylistSortArgs {
    pub urn: String,
    pub sort: TrackSort,
}

pub(crate) fn register_methods(app: &mut Builder) {
    app.method("settings.patch", patch)
        .method("settings.reset", reset)
        .method("settings.set_eq_band", set_eq_band)
        .method("settings.apply_eq_preset", apply_eq_preset)
        .method("settings.save_eq_custom_preset", save_eq_custom_preset)
        .method("settings.delete_eq_custom_preset", delete_eq_custom_preset)
        .method("settings.set_video_kind_on", set_video_kind_on)
        .method("settings.set_playlist_sort", set_playlist_sort);
}

fn bad_args(message: String) -> RpcError {
    RpcError::new(RpcError::BAD_ARGS, message)
}

async fn patch(app: App, args: SettingsPatch) -> Result<Settings, RpcError> {
    let (_, next) = app
        .state::<SettingsHandle>()
        .mutate(|settings| apply_patch(settings, args.0))
        .map_err(bad_args)?;
    Ok(next)
}

async fn reset(app: App, args: Option<ResetArgs>) -> Result<Settings, RpcError> {
    let keys = args.and_then(|a| a.keys);
    let (_, next) = app
        .state::<SettingsHandle>()
        .mutate(|settings| apply_reset(settings, keys.as_deref()))
        .map_err(bad_args)?;
    Ok(next)
}

async fn set_eq_band(app: App, args: SetEqBandArgs) -> Result<Settings, RpcError> {
    let (_, next) = app
        .state::<SettingsHandle>()
        .mutate(|settings| set_band(settings, args.index, args.gain))
        .map_err(bad_args)?;
    Ok(next)
}

async fn apply_eq_preset(app: App, args: ApplyEqPresetArgs) -> Result<Settings, RpcError> {
    let (_, next) = app
        .state::<SettingsHandle>()
        .mutate(|settings| apply_preset(settings, &args.id))
        .map_err(bad_args)?;
    Ok(next)
}

async fn save_eq_custom_preset(
    app: App,
    args: SaveEqCustomPresetArgs,
) -> Result<EqCustomPreset, RpcError> {
    let (saved, _) = app
        .state::<SettingsHandle>()
        .mutate(|settings| save_custom_preset(settings, &args.name))
        .map_err(bad_args)?;
    Ok(saved)
}

async fn delete_eq_custom_preset(
    app: App,
    args: DeleteEqCustomPresetArgs,
) -> Result<Settings, RpcError> {
    let (_, next) = app
        .state::<SettingsHandle>()
        .mutate(|settings| {
            delete_custom_preset(settings, &args.id);
            Ok::<(), String>(())
        })
        .map_err(bad_args)?;
    Ok(next)
}

async fn set_video_kind_on(app: App, args: SetVideoKindOnArgs) -> Result<Settings, RpcError> {
    let (_, next) = app
        .state::<SettingsHandle>()
        .mutate(|settings| {
            if args.on {
                settings.video_off.retain(|&kind| kind != args.kind);
            } else {
                settings.video_off.push(args.kind);
            }
            normalize(settings);
            Ok::<(), String>(())
        })
        .map_err(bad_args)?;
    Ok(next)
}

async fn set_playlist_sort(app: App, args: SetPlaylistSortArgs) -> Result<Settings, RpcError> {
    let urn = args.urn.trim().to_owned();
    if urn.is_empty() {
        return Err(bad_args("playlist urn must not be empty".to_owned()));
    }
    let (_, next) = app
        .state::<SettingsHandle>()
        .mutate(|settings| {
            settings.playlist_sorts.insert(urn, args.sort);
            normalize(settings);
            Ok::<(), String>(())
        })
        .map_err(bad_args)?;
    Ok(next)
}

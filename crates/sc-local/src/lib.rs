mod args;
mod covers;
mod describe;
mod fs;
mod import;
pub mod legacy;
mod library;
mod local;
mod merge;
mod missing;
mod model;
mod player;
mod playlists;
mod rpc;
mod scan;
mod stored;
mod sync;
mod tags;
mod text;
mod types;
mod view;

use sc_app::Builder;
use sc_store::{Error as StoreError, Store};

pub use args::{
    LocalFilterArg, LocalIdArg, LocalIdsArg, LocalOpenPlaylistArg, LocalPlayArg, LocalPlayScope,
    LocalPlaylistCreateArg, LocalPlaylistRenameArg, LocalPlaylistTracksArg, LocalQueryArg,
    LocalSortArg,
};
pub use covers::{COVER_ROUTE, cover_url, covers_dir};
pub use fs::{FileStat, LocalFile, LocalFs, StdFs};
pub use legacy::LEGACY_FILE;
pub use local::{
    Deps, IMPORT_KEY, IMPORTED_EVENT, LIBRARY_KEY, Local, PLAYLIST_FAMILY, TRACK_FAMILY, VIEW_KEY,
};
pub use model::{LOCAL_PREFIX, is_local_urn, local_id_of, local_urn};
pub use scan::{
    AUDIO_EXTENSIONS, ScanLimits, folder_id_for_path, is_audio_file, is_drop_candidate,
    track_id_for_path,
};
pub use types::{
    LocalFailReason, LocalFilter, LocalFolder, LocalImportFailure, LocalImportOutcome,
    LocalImportResult, LocalImportSkip, LocalImportState, LocalLibraryView, LocalPlaylistAddResult,
    LocalPlaylistItem, LocalScanProgress, LocalSkipReason, LocalSort, LocalTrackItem,
    LocalViewState,
};

pub fn register(app: &mut Builder, store: &Store, deps: Deps) -> Result<Local, StoreError> {
    let local = Local::start(app, store, deps)?;
    app.provide(local.clone());
    rpc::register_methods(app);
    app.route(COVER_ROUTE, covers::serve);
    Ok(local)
}

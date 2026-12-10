use crate::common;

use std::fs;

use sc_i18n::Lang;
use sc_local::{
    IMPORT_KEY, IMPORTED_EVENT, LIBRARY_KEY, LocalFailReason, LocalFilter, LocalSkipReason,
    LocalSort, PLAYLIST_FAMILY, TRACK_FAMILY, VIEW_KEY, local_urn, track_id_for_path,
};
use serde_json::json;

#[test]
fn every_local_i18n_key_exists_in_all_languages() {
    let mut keys = vec![
        "local.badge",
        "local.unknown_artist",
        "local.audio_files",
        "local.file_missing",
        "local.tab",
        "local.library_title",
        "local.drop_title",
        "local.drop_hint",
        "local.add_files",
        "local.add_folder",
        "local.on_disk",
        "local.files_count_one",
        "local.files_count_few",
        "local.files_count_many",
        "local.files_count_other",
        "local.rescan",
        "local.rescan_hint",
        "local.folders_hint",
        "local.remove_folder",
        "local.scanning",
        "local.added_one",
        "local.added_few",
        "local.added_many",
        "local.added_other",
        "local.nothing_new",
        "local.import_failed",
        "local.play_now",
        "local.show",
        "local.empty",
        "local.search_empty",
        "local.list_format",
        "local.stamp_missing",
        "local.play_next",
        "local.queued_next",
        "local.show_in_folder",
        "local.remove_from_library",
        "local.remove_from_playlist",
        "local.add_to_playlist",
        "local.added_to_playlist",
        "local.already_in_playlist",
        "local.new_playlist",
        "local.playlist_name",
        "local.save",
        "local.playlists_title",
        "local.playlist_kind",
        "local.playlist_empty",
        "local.on_this_device",
        "local.delete_playlist",
        "local.delete_playlist_confirm",
        "local.tracks_count_one",
        "local.tracks_count_few",
        "local.tracks_count_many",
        "local.tracks_count_other",
        "local.drop_overlay_title",
        "local.drop_overlay_hint",
        "local.drop_count_one",
        "local.drop_count_few",
        "local.drop_count_many",
        "local.drop_count_other",
    ];
    for reason in [
        LocalSkipReason::Unsupported,
        LocalSkipReason::Hidden,
        LocalSkipReason::Duplicate,
        LocalSkipReason::Excluded,
        LocalSkipReason::Limit,
    ] {
        keys.push(reason.text_key());
    }
    for reason in [LocalFailReason::Unreadable, LocalFailReason::Corrupt] {
        keys.push(reason.text_key());
    }
    for filter in [
        LocalFilter::All,
        LocalFilter::Available,
        LocalFilter::Missing,
    ] {
        keys.push(filter.text_key());
    }
    for sort in [
        LocalSort::Custom,
        LocalSort::Recent,
        LocalSort::Title,
        LocalSort::Artist,
        LocalSort::Duration,
        LocalSort::Size,
    ] {
        keys.push(sort.text_key());
    }

    for lang in Lang::ALL {
        for key in &keys {
            assert_ne!(&sc_i18n::text(lang, key), key, "{key} missing in {lang:?}");
        }
    }
    assert_ne!(sc_i18n::text(Lang::Es, "local.stamp_missing"), "NOT FOUND");
    assert_ne!(sc_i18n::text(Lang::Fr, "local.stamp_missing"), "NOT FOUND");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn language_change_updates_unknown_artist_and_typescript_exports_cleanly() {
    let rig = common::build_rig_with_settings(false);
    let music = rig.dir.path().join("music");
    fs::create_dir_all(&music).unwrap();
    let wav = music.join("untitled.wav");
    fs::write(&wav, common::wav_bytes(1.0)).unwrap();

    rig.local.import_paths(vec![wav.clone()]).await.unwrap();
    let urn = local_urn(&track_id_for_path(&wav));
    let key = format!("{TRACK_FAMILY}{urn}");
    assert_eq!(
        common::slice(&rig.app, &key)["track"]["user"]["username"],
        "Unknown artist"
    );

    rig.app
        .dispatch("settings.patch", json!({ "language": "ru" }))
        .await
        .unwrap();
    let updated = common::wait_slice(&rig.app, &key, |v| {
        v["track"]["user"]["username"] == "Неизвестный исполнитель"
    })
    .await;
    assert_eq!(
        updated["track"]["user"]["username"],
        "Неизвестный исполнитель"
    );

    let ts = rig.app.typescript();
    for expected in [
        "LocalLibraryView",
        "LocalViewState",
        "LocalImportState",
        "LocalTrackItem",
        "LocalPlaylistItem",
        "LocalImportResult",
        "LocalSort",
        "LocalFilter",
        LIBRARY_KEY,
        VIEW_KEY,
        IMPORT_KEY,
        TRACK_FAMILY,
        PLAYLIST_FAMILY,
        IMPORTED_EVENT,
        "local.pick_files",
        "local.pick_folders",
        "local.rescan",
        "local.check_missing",
        "local.playlist_create",
        "local.playlist_reorder",
        "local.set_sort",
        "local.set_filter",
        "local.set_query",
        "local.set_selection",
    ] {
        assert!(ts.contains(expected), "{expected} missing in generated TS");
    }
}

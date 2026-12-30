use crate::common;

use std::collections::BTreeSet;

use sc_api::testing::{Reply, Server};
use sc_i18n::Lang;
use sc_import::{
    CHUNK_FAMILY, Endpoints, HISTORY_KEY, ImportFailureAction, ImportFailureCode, ImportKind,
    ImportPendingState, ImportSourceKind, ImportStage, ImportTab, MISSED_KEY, NOTICE_EVENT,
    STATE_KEY, SYNC_KEY,
};

use common::{RigSpec, build_rig, me_reply, subscription_reply};

#[tokio::test]
async fn all_import_i18n_keys_exist_in_7_languages_and_ts_exports_without_duplicates() {
    let codes = [
        ImportFailureCode::SessionExpired,
        ImportFailureCode::YmTokenInvalid,
        ImportFailureCode::YmUnavailable,
        ImportFailureCode::SearchUnavailable,
        ImportFailureCode::SourceUnavailable,
        ImportFailureCode::SourceNotFound,
        ImportFailureCode::SourceUnparsed,
        ImportFailureCode::SourceEmpty,
        ImportFailureCode::BadLink,
        ImportFailureCode::BadFile,
        ImportFailureCode::PlaylistNotSynced,
        ImportFailureCode::SaveFailed,
        ImportFailureCode::TargetMissing,
        ImportFailureCode::NoPlaylistSelected,
        ImportFailureCode::PremiumRequired,
        ImportFailureCode::Unknown,
    ];
    let mut keys: Vec<&'static str> = vec![
        "import.title",
        "import.default_title",
        "import.list_files",
        "import.pick_list_file",
        "import.saved_one",
        "import.saved_few",
        "import.saved_many",
        "import.saved_other",
        "import.sync_toast_one",
        "import.sync_toast_other",
    ];
    for code in codes {
        keys.push(code.text_key());
        keys.push(code.hint_key(None));
        keys.push(code.action().text_key());
    }
    for kind in [ImportKind::Spotify, ImportKind::Yandex, ImportKind::Youtube] {
        keys.push(ImportFailureCode::SourceNotFound.hint_key(Some(kind)));
    }
    for s in [
        ImportSourceKind::Spotify,
        ImportSourceKind::Yandex,
        ImportSourceKind::Youtube,
    ] {
        keys.push(s.text_key());
    }
    for st in [
        ImportStage::Reading,
        ImportStage::Matching,
        ImportStage::Review,
        ImportStage::Saving,
        ImportStage::Done,
    ] {
        keys.push(st.text_key());
    }
    for t in [ImportTab::Yandex, ImportTab::Link, ImportTab::Text] {
        keys.push(t.text_key());
    }
    for p in [
        ImportPendingState::Queued,
        ImportPendingState::Delayed,
        ImportPendingState::Failed,
        ImportPendingState::Relogin,
    ] {
        keys.push(p.text_key());
    }
    for a in [
        ImportFailureAction::Retry,
        ImportFailureAction::Reconnect,
        ImportFailureAction::Signin,
        ImportFailureAction::Change,
    ] {
        keys.push(a.text_key());
    }
    for lang in Lang::ALL {
        for key in &keys {
            assert_ne!(&sc_i18n::text(lang, key), key, "{key} missing in {lang:?}");
        }
    }

    let api = Server::start(|hit| match hit.path.split('?').next().unwrap_or("") {
        "/me" => me_reply(true),
        "/me/subscription" => subscription_reply(true),
        _ => Reply::json(200, "{}"),
    })
    .await;
    let rig = build_rig(RigSpec::with_api(api.base.clone(), Endpoints::default())).await;
    let ts = rig.app.typescript();
    assert!(!ts.contains("bigint"), "unexpected bigint in TS output");
    let mut seen = BTreeSet::new();
    for line in ts.lines() {
        if let Some(rest) = line.strip_prefix("export type ") {
            let name = rest.split(" = ").next().unwrap();
            assert!(seen.insert(name.to_string()), "duplicate TS type {name}");
        }
    }
    for expected in [
        "ImportState",
        "ImportHistoryEntry",
        "ImportSyncState",
        "ImportRowChunk",
        "ImportNotice",
        "ImportFailureCode",
        STATE_KEY,
        HISTORY_KEY,
        SYNC_KEY,
        MISSED_KEY,
        CHUNK_FAMILY,
        NOTICE_EVENT,
        "import.start",
        "import.stop",
        "import.save",
        "import.missed_text",
        "import.sync_enable",
        "import.sync_reconnect",
        "import.spotify_library",
        "import.vk_library",
        "SpotifyLibrary",
        "VkLibrary",
    ] {
        assert!(ts.contains(expected), "{expected} missing in generated TS");
    }
}

#[test]
fn plural_forms_follow_cldr() {
    use sc_i18n::Lang;
    use sc_import::plural_suffix;

    let cases = [
        (Lang::En, [(0, "other"), (1, "one"), (2, "other")]),
        (Lang::Es, [(0, "other"), (1, "one"), (2, "other")]),
        (Lang::Fr, [(0, "one"), (1, "one"), (2, "other")]),
        (Lang::Pt, [(0, "one"), (1, "one"), (2, "other")]),
        (Lang::Tr, [(0, "other"), (1, "one"), (2, "other")]),
        (Lang::Ko, [(0, "other"), (1, "other"), (2, "other")]),
        (Lang::Zh, [(0, "other"), (1, "other"), (2, "other")]),
        (Lang::Ru, [(0, "many"), (1, "one"), (2, "few")]),
    ];
    for (lang, expected) in cases {
        for (count, form) in expected {
            assert_eq!(plural_suffix(lang, count), form, "{lang:?} {count}");
        }
    }
    assert_eq!(plural_suffix(Lang::Ru, 21), "one");
    assert_eq!(plural_suffix(Lang::Ru, 12), "many");
    assert_eq!(plural_suffix(Lang::Fr, 1_000_000), "many");
    assert_eq!(plural_suffix(Lang::Es, 2_000_000), "many");
}

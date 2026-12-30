use sc_i18n::{Lang, text, text_with};

use crate::failure::{ImportFailureAction, ImportFailureCode};
use crate::types::{
    DestinationMode, ImportKind, ImportPendingState, ImportSourceKind, ImportStage, ImportTab,
};

pub fn plural_suffix(lang: Lang, count: usize) -> &'static str {
    let millions = count != 0 && count.is_multiple_of(1_000_000);
    match lang {
        Lang::Ru | Lang::Uk => {
            let m10 = count % 10;
            let m100 = count % 100;
            if m10 == 1 && m100 != 11 {
                "one"
            } else if (2..=4).contains(&m10) && !(12..=14).contains(&m100) {
                "few"
            } else {
                "many"
            }
        }
        Lang::Ar => {
            let m100 = count % 100;
            if count == 0 {
                "zero"
            } else if count == 1 {
                "one"
            } else if count == 2 {
                "two"
            } else if (3..=10).contains(&m100) {
                "few"
            } else if (11..=99).contains(&m100) {
                "many"
            } else {
                "other"
            }
        }
        Lang::Ko | Lang::Zh => "other",
        Lang::En | Lang::Tr | Lang::De => {
            if count == 1 {
                "one"
            } else {
                "other"
            }
        }
        Lang::Fr | Lang::Pt => {
            if count <= 1 {
                "one"
            } else if millions {
                "many"
            } else {
                "other"
            }
        }
        Lang::Es => {
            if count == 1 {
                "one"
            } else if millions {
                "many"
            } else {
                "other"
            }
        }
    }
}

pub(crate) fn default_title(lang: Lang) -> String {
    text(lang, "import.default_title")
}

pub(crate) fn notify_title(lang: Lang) -> String {
    text(lang, "import.title")
}

pub(crate) fn notify_body(lang: Lang, count: usize, playlist_title: Option<&str>) -> String {
    let key = format!("import.saved_{}", plural_suffix(lang, count));
    let num = count.to_string();
    let saved = text_with(lang, &key, &[("count", &num)]);
    match playlist_title {
        Some(title) if !title.is_empty() => format!("{title}: {saved}"),
        _ => saved,
    }
}

pub(crate) fn list_files_label(lang: Lang) -> String {
    text(lang, "import.list_files")
}

pub(crate) fn pick_list_title(lang: Lang) -> String {
    text(lang, "import.pick_list_file")
}

impl ImportFailureCode {
    pub const fn text_key(self) -> &'static str {
        match self {
            Self::SessionExpired => "import.err_session_expired",
            Self::YmTokenInvalid => "import.err_ym_token_invalid",
            Self::YmUnavailable => "import.err_ym_unavailable",
            Self::SearchUnavailable => "import.err_search_unavailable",
            Self::SourceUnavailable => "import.err_source_unavailable",
            Self::SourceNotFound => "import.err_source_not_found",
            Self::SourceUnparsed => "import.err_source_unparsed",
            Self::SourceEmpty => "import.err_source_empty",
            Self::BadLink => "import.err_bad_link",
            Self::BadFile => "import.err_bad_file",
            Self::PlaylistNotSynced => "import.err_playlist_not_synced",
            Self::SaveFailed => "import.err_save_failed",
            Self::TargetMissing => "import.err_target_missing",
            Self::NoPlaylistSelected => "import.err_no_playlist_selected",
            Self::PremiumRequired => "import.err_premium_required",
            Self::Unknown => "import.err_unknown",
        }
    }

    pub const fn hint_key(self, kind: Option<ImportKind>) -> &'static str {
        match (self, kind) {
            (
                Self::SourceNotFound,
                Some(ImportKind::Spotify | ImportKind::SpotifyLikes | ImportKind::SpotifyPlaylist),
            ) => "import.hint_source_not_found_spotify",
            (
                Self::SourceNotFound,
                Some(ImportKind::Yandex | ImportKind::YmLikes | ImportKind::YmPlaylist),
            ) => "import.hint_source_not_found_yandex",
            (Self::SourceNotFound, Some(ImportKind::Youtube)) => {
                "import.hint_source_not_found_youtube"
            }
            (Self::SessionExpired, _) => "import.hint_session_expired",
            (Self::YmTokenInvalid, _) => "import.hint_ym_token_invalid",
            (Self::YmUnavailable, _) => "import.hint_ym_unavailable",
            (Self::SearchUnavailable, _) => "import.hint_search_unavailable",
            (Self::SourceUnavailable, _) => "import.hint_source_unavailable",
            (Self::SourceNotFound, _) => "import.hint_source_not_found",
            (Self::SourceUnparsed, _) => "import.hint_source_unparsed",
            (Self::SourceEmpty, _) => "import.hint_source_empty",
            (Self::BadLink, _) => "import.hint_bad_link",
            (Self::BadFile, _) => "import.hint_bad_file",
            (Self::PlaylistNotSynced, _) => "import.hint_playlist_not_synced",
            (Self::SaveFailed, _) => "import.hint_save_failed",
            (Self::TargetMissing, _) => "import.hint_unknown",
            (Self::NoPlaylistSelected, _) => "import.hint_no_playlist_selected",
            (Self::PremiumRequired, _) => "import.hint_premium_required",
            (Self::Unknown, _) => "import.hint_unknown",
        }
    }
}

impl ImportFailureAction {
    pub const fn text_key(self) -> &'static str {
        match self {
            Self::Retry => "import.action_retry",
            Self::Reconnect => "import.action_reconnect",
            Self::Signin => "import.action_signin",
            Self::Change => "import.action_change",
        }
    }
}

impl ImportSourceKind {
    pub const fn text_key(self) -> &'static str {
        match self {
            Self::Spotify => "import.source_spotify",
            Self::Yandex => "import.source_yandex",
            Self::Youtube => "import.source_youtube",
        }
    }
}

impl ImportStage {
    pub const fn text_key(self) -> &'static str {
        match self {
            Self::Reading => "import.step_reading",
            Self::Matching => "import.step_matching",
            Self::Review => "import.step_review",
            Self::Saving => "import.step_saving",
            Self::Done => "import.step_done",
        }
    }
}

impl ImportTab {
    pub const fn text_key(self) -> &'static str {
        match self {
            Self::Yandex => "import.tab_yandex",
            Self::Link => "import.tab_link",
            Self::Text => "import.tab_text",
        }
    }
}

impl DestinationMode {
    pub const fn text_key(self) -> &'static str {
        match self {
            Self::Create => "import.mode_create",
            Self::Likes => "import.mode_likes",
            Self::Existing => "import.mode_existing",
        }
    }
}

impl ImportPendingState {
    pub const fn text_key(self) -> &'static str {
        match self {
            Self::Queued => "import.pending",
            Self::Delayed => "import.delayed",
            Self::Failed => "import.create_failed",
            Self::Relogin => "import.relogin",
        }
    }
}

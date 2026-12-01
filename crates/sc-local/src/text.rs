use std::sync::Weak;

use sc_app::{Change, Store as AppStore};
use sc_i18n::{Lang, text, text_with};
use tokio::sync::broadcast;
use tokio::sync::broadcast::error::RecvError;

use crate::local::{Inner, Local};
use crate::types::{LocalFailReason, LocalFilter, LocalImportOutcome, LocalSkipReason, LocalSort};

const SETTINGS_KEY: &str = "settings.core";

pub(crate) fn language_of(store: &AppStore) -> Lang {
    store
        .get(SETTINGS_KEY)
        .and_then(|slice| slice.value["language"].as_str().map(Lang::parse))
        .unwrap_or_default()
}

pub(crate) async fn language_loop(
    weak: Weak<Inner>,
    app_store: AppStore,
    mut changes: broadcast::Receiver<Change>,
) {
    loop {
        match changes.recv().await {
            Ok(Change::Slice(slice)) if &*slice.key == SETTINGS_KEY => {
                let Some(inner) = weak.upgrade() else {
                    return;
                };
                if let Some(code) = slice.value["language"].as_str() {
                    Local(inner).set_language(Lang::parse(code));
                }
            }
            Ok(_) => {}
            Err(RecvError::Lagged(_)) => {
                let Some(inner) = weak.upgrade() else {
                    return;
                };
                Local(inner).set_language(language_of(&app_store));
            }
            Err(RecvError::Closed) => return,
        }
    }
}

pub(crate) fn plural_suffix(lang: Lang, count: usize) -> &'static str {
    match lang {
        Lang::Ru => {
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
        Lang::Ko | Lang::Tr => "other",
        Lang::En | Lang::Es | Lang::Fr | Lang::Pt => {
            if count == 1 {
                "one"
            } else {
                "other"
            }
        }
    }
}

pub(crate) fn unknown_artist(lang: Lang) -> String {
    text(lang, "local.unknown_artist")
}

pub(crate) fn audio_files_label(lang: Lang) -> String {
    text(lang, "local.audio_files")
}

pub(crate) fn import_message(lang: Lang, outcome: LocalImportOutcome, added: usize) -> String {
    match outcome {
        LocalImportOutcome::Added => {
            let key = format!("local.added_{}", plural_suffix(lang, added));
            let count = added.to_string();
            text_with(lang, &key, &[("count", &count)])
        }
        LocalImportOutcome::NothingNew => text(lang, "local.nothing_new"),
        LocalImportOutcome::Failed => text(lang, "local.import_failed"),
    }
}

pub(crate) fn playlist_add_message(lang: Lang, title: &str, added: usize) -> String {
    let key = if added > 0 {
        "local.added_to_playlist"
    } else {
        "local.already_in_playlist"
    };
    text_with(lang, key, &[("title", title)])
}

impl LocalSkipReason {
    pub const fn text_key(self) -> &'static str {
        match self {
            Self::Unsupported => "local.skip_unsupported",
            Self::Hidden => "local.skip_hidden",
            Self::Duplicate => "local.skip_duplicate",
            Self::Excluded => "local.skip_excluded",
            Self::Limit => "local.skip_limit",
        }
    }
}

impl LocalFailReason {
    pub const fn text_key(self) -> &'static str {
        match self {
            Self::Unreadable => "local.fail_unreadable",
            Self::Corrupt => "local.fail_corrupt",
        }
    }
}

impl LocalFilter {
    pub const fn text_key(self) -> &'static str {
        match self {
            Self::All => "local.filter_all",
            Self::Available => "local.filter_available",
            Self::Missing => "local.filter_missing",
        }
    }
}

impl LocalSort {
    pub const fn text_key(self) -> &'static str {
        match self {
            Self::Custom => "local.sort_custom",
            Self::Recent => "local.sort_recent",
            Self::Title => "local.sort_title",
            Self::Artist => "local.sort_artist",
            Self::Duration => "local.sort_duration",
            Self::Size => "local.sort_size",
        }
    }
}

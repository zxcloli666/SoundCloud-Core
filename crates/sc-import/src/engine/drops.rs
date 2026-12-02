use std::path::{Path, PathBuf};

use super::Import;
use crate::sync_types::ImportNotice;
use crate::types::{ImportPrefill, ImportTab};

pub(crate) fn is_list_file(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            ["txt", "csv", "tsv"]
                .iter()
                .any(|list| ext.eq_ignore_ascii_case(list))
        })
}

impl Import {
    pub fn drag_enter(&self, paths: &[PathBuf]) {
        self.set_dropping(paths.iter().any(|path| is_list_file(path)));
    }

    pub fn drag_leave(&self) {
        self.set_dropping(false);
    }

    pub async fn drop_list(&self, paths: &[PathBuf]) -> bool {
        self.set_dropping(false);
        let Some(path) = paths.iter().find(|path| is_list_file(path)) else {
            return false;
        };
        match self.read_list_path(path).await {
            Ok(loaded) => self.open_dialog(Some(ImportPrefill {
                tab: ImportTab::Text,
                value: loaded.text,
            })),
            Err(code) => {
                tracing::warn!(?code, "[Import] dropped list file was not read");
                self.0.notice.emit(&ImportNotice::ListFileError { code });
            }
        }
        true
    }

    fn set_dropping(&self, dropping: bool) {
        let mut state = self.lock();
        if state.dropping != dropping {
            state.dropping = dropping;
            self.publish_state_with(&state);
        }
    }
}

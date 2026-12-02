use std::sync::atomic::Ordering;
use std::time::Instant;

use sc_i18n::{plural_suffix, text, text_with};
use sc_notify::{Alert, SoundKind, cut_body, one_line};

use crate::LibraryNotice;
use crate::discovery::releases::Announcement;
use crate::library::{Library, lock};

pub const RELEASES_OPEN_EVENT: &str = "library.releases_open";

const RELEASE_ALERT_PREFIX: &str = "releases:";
const RELEASE_ALERT_GROUP: &str = "releases";

pub(crate) struct PendingReleaseToast {
    pub at: Instant,
    pub body: String,
}

impl Library {
    pub(crate) fn notify_releases(&self, summary: &Announcement) {
        if self.0.window.read(|state| state.focused) {
            return;
        }
        let lang = self.lang();
        let title = text(lang, "library.releases_title");
        let mut names = summary.artists.join(", ");
        if summary.more {
            names.push_str("...");
        }
        let count = summary.count.to_string();
        let key = format!(
            "library.releases_notify_body_{}",
            plural_suffix(lang, summary.count as u64)
        );
        let raw_body = text_with(lang, &key, &[("count", &count), ("artists", &names)]);
        let body = cut_body(&one_line(&raw_body));
        let seq = self.0.release_notify_seq.fetch_add(1, Ordering::Relaxed) + 1;
        *lock(&self.0.pending_release_toast) = Some(PendingReleaseToast {
            at: Instant::now(),
            body: body.clone(),
        });
        self.0.notifier.show(Alert {
            id: format!("{RELEASE_ALERT_PREFIX}{seq}"),
            title: Some(title),
            body,
            sound: SoundKind::Default,
            group: Some(RELEASE_ALERT_GROUP.to_string()),
        });
    }

    pub(crate) fn on_window_focused(&self) {
        let Some(pending) = lock(&self.0.pending_release_toast).take() else {
            return;
        };
        if pending.at.elapsed() > self.0.timing.release_open_window {
            return;
        }
        self.0.notice.emit(&LibraryNotice::ReleasesReady {
            body: pending.body,
            open_label: text(self.lang(), "library.releases_open"),
        });
    }

    pub(crate) fn on_release_clicked(&self, id: &str) {
        if !id.starts_with(RELEASE_ALERT_PREFIX) {
            return;
        }
        self.clear_pending_release_toast();
        self.0.releases_open.emit(&());
    }

    pub(crate) fn clear_pending_release_toast(&self) {
        *lock(&self.0.pending_release_toast) = None;
    }
}

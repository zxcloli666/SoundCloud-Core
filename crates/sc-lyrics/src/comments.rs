use std::collections::HashSet;

use sc_library::ListKey;

use crate::lyrics::{Lyrics, State, is_local};
use crate::timeline;
use crate::view::CommentsTimeline;

const COMMENT_FAMILY: &str = "comment:";

#[derive(Default)]
pub(crate) struct Comments {
    pub on: bool,
    track: Option<String>,
    key: Option<ListKey>,
    family: String,
    stamps: Vec<u32>,
    known: HashSet<String>,
    view: CommentsTimeline,
    republish: bool,
    pub dirty: bool,
}

impl Comments {
    pub fn cares(&self, key: &str) -> bool {
        if self.track.is_none() {
            return false;
        }
        key == self.family
            || key
                .strip_prefix(COMMENT_FAMILY)
                .is_some_and(|urn| self.known.contains(urn))
    }
}

impl Lyrics {
    pub fn follow_comments(&self, on: bool) {
        self.state().comments.on = on;
        self.wake();
    }

    pub(crate) fn mark_comments(&self, key: &str) -> bool {
        let mut state = self.state();
        let cares = state.comments.cares(key);
        if cares {
            state.comments.dirty = true;
        }
        cares
    }

    pub(crate) fn stale_comments(&self) {
        self.state().comments.dirty = true;
    }

    pub(crate) fn sync_comments(&self, state: &mut State, playing: Option<&str>) {
        let comments = &mut state.comments;
        let want = playing.filter(|urn| comments.on && !is_local(urn));
        if comments.track.as_deref() != want {
            if let Some(key) = comments.key.take() {
                self.0.library.close(&key.normal());
            }
            *comments = Comments {
                on: comments.on,
                ..Comments::default()
            };
            if let Some(urn) = want {
                let key = ListKey::TimedComments {
                    urn: urn.to_owned(),
                };
                comments.family = self.0.library.open(key.clone());
                comments.key = Some(key);
                comments.track = Some(urn.to_owned());
                comments.view.track = Some(urn.to_owned());
                comments.view.loading = true;
            }
            comments.dirty = true;
            comments.republish = true;
        }
        if comments.dirty {
            comments.dirty = false;
            self.read_comments(comments);
        }
    }

    fn read_comments(&self, comments: &mut Comments) {
        let Some(list) = self.0.store.get(&comments.family) else {
            return;
        };
        let loading = ["loading", "fetching"]
            .iter()
            .any(|field| list.value[field] == true);
        let urns: Vec<String> = list.value["items"]
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        let mut timed: Vec<(u32, String)> = urns
            .iter()
            .filter_map(|urn| {
                let comment = self.0.store.get(&format!("{COMMENT_FAMILY}{urn}"))?;
                let stamp = u32::try_from(comment.value["timestamp"].as_u64()?).ok()?;
                let text = comment.value["body"].as_str()?;
                (!text.trim().is_empty()).then(|| (stamp, urn.clone()))
            })
            .collect();
        timed.sort_by_key(|(stamp, _)| *stamp);
        comments.stamps = timed.iter().map(|(stamp, _)| *stamp).collect();
        comments.view.items = timed.into_iter().map(|(_, urn)| urn).collect();
        comments.known = urns.into_iter().collect();
        comments.view.loading = loading;
        comments.republish = true;
    }

    pub(crate) fn locate_comments(
        &self,
        state: &mut State,
        pos: f64,
        floating: bool,
    ) -> Option<f64> {
        let comments = &mut state.comments;
        let here = timeline::locate(&comments.stamps, pos, floating);
        let moved = comments.view.active != here.active || comments.view.shown != here.shown;
        comments.view.active = here.active;
        comments.view.shown = here.shown;
        if moved || comments.republish {
            comments.republish = false;
            self.0.comments.set_if_changed(comments.view.clone());
        }
        here.next
    }
}

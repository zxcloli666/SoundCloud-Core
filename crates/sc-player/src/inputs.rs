use std::collections::HashSet;
use std::pin::Pin;
use std::sync::Arc;

use sc_api::ApiError;
use sc_model::Track;

use crate::event::SkipReason;
use crate::player::Player;
use crate::types::Action;

pub type Director = Arc<dyn Fn(Action) -> bool + Send + Sync>;
pub type TrackFilter = Arc<dyn Fn(&Track) -> bool + Send + Sync>;
pub type LikesFeed = Arc<
    dyn Fn() -> Pin<Box<dyn Future<Output = Result<Vec<Track>, ApiError>> + Send>> + Send + Sync,
>;
pub type StartGate =
    Arc<dyn Fn(String) -> Pin<Box<dyn Future<Output = Option<f64>> + Send>> + Send + Sync>;

pub(crate) struct Inputs {
    pub director: Option<Director>,
    pub disliked: HashSet<String>,
    pub liked: HashSet<String>,
    pub hidden: Option<TrackFilter>,
    pub all_likes: Option<LikesFeed>,
    pub start_gate: Option<StartGate>,
    pub room_crossfade: bool,
    pub requested_crossfade_ms: Option<u64>,
    pub rate_nudge: f64,
}

impl Default for Inputs {
    fn default() -> Self {
        Self {
            director: None,
            disliked: HashSet::new(),
            liked: HashSet::new(),
            hidden: None,
            all_likes: None,
            start_gate: None,
            room_crossfade: false,
            requested_crossfade_ms: None,
            rate_nudge: 1.0,
        }
    }
}

impl Inputs {
    pub fn skip_reason(&self, track: &Track) -> Option<SkipReason> {
        if self.disliked.contains(&track.urn) {
            return Some(SkipReason::Disliked);
        }
        let hidden = self.hidden.as_ref().is_some_and(|hidden| hidden(track));
        hidden.then_some(SkipReason::Hidden)
    }

    pub fn skips(&self, track: &Track) -> bool {
        self.skip_reason(track).is_some()
    }

    pub fn shown(&self, track: &Track) -> bool {
        !self.hidden.as_ref().is_some_and(|hidden| hidden(track))
    }

    pub fn shown_wave(&self, track: &Track, hide_liked: bool) -> bool {
        self.shown(track) && (!hide_liked || !self.liked.contains(&track.urn))
    }
}

impl Player {
    pub fn set_director(&self, director: Option<Director>) {
        self.inputs().director = director;
    }

    pub fn allowed(&self, action: Action) -> bool {
        let director = self.inputs().director.clone();
        director.is_none_or(|director| director(action))
    }

    pub fn set_disliked(&self, urns: HashSet<String>) {
        self.inputs().disliked = urns;
    }

    pub fn set_liked(&self, urns: HashSet<String>) {
        self.inputs().liked = urns;
    }

    pub fn set_hidden(&self, hidden: Option<TrackFilter>) {
        self.inputs().hidden = hidden;
    }

    pub fn set_all_likes(&self, feed: Option<LikesFeed>) {
        self.inputs().all_likes = feed;
    }
}

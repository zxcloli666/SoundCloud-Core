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
    pub profile: Arc<crate::wave::Profile>,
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
            profile: Default::default(),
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

fn contains_alias(set: &HashSet<String>, track: &Track) -> bool {
    sc_model::track_id(&track.urn).is_some_and(|id| set.contains(id))
        || sc_model::canonical_track_urn(&track.urn).is_some_and(|id| set.contains(&id))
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

    pub fn shown_wave(&self, track: &Track, hide_liked: bool) -> bool {
        !self.skips(track)
            && !contains_alias(&self.disliked, track)
            && (!hide_liked
                || !(self.liked.contains(&track.urn)
                    || contains_alias(&self.liked, track)
                    || track.user_favorite == Some(true)
                    || track.user_superlike == Some(true)))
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
        let mut inputs = self.inputs();
        Arc::make_mut(&mut inputs.profile).retain_reactions(&urns, false);
        inputs.disliked = urns;
    }

    pub fn set_liked(&self, urns: HashSet<String>) {
        let mut inputs = self.inputs();
        Arc::make_mut(&mut inputs.profile).retain_reactions(&urns, true);
        inputs.liked = urns;
    }

    pub fn set_hidden(&self, hidden: Option<TrackFilter>) {
        self.inputs().hidden = hidden;
    }

    pub fn set_all_likes(&self, feed: Option<LikesFeed>) {
        self.inputs().all_likes = feed;
    }
}

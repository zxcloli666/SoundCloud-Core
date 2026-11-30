use std::collections::HashSet;
use std::sync::Arc;

use sc_model::Track;

use crate::event::SkipReason;
use crate::player::Player;
use crate::types::Action;

pub type Director = Arc<dyn Fn(Action) -> bool + Send + Sync>;
pub type TrackFilter = Arc<dyn Fn(&Track) -> bool + Send + Sync>;

#[derive(Default)]
pub(crate) struct Inputs {
    pub director: Option<Director>,
    pub disliked: HashSet<String>,
    pub hidden: Option<TrackFilter>,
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

    pub fn set_hidden(&self, hidden: Option<TrackFilter>) {
        self.inputs().hidden = hidden;
    }
}

use std::collections::HashMap;
use std::time::Duration;

use sc_api::ApiError;
use tokio::time::Instant;

use crate::LibraryNotice;
use crate::aged::AgedMap;
use crate::library::Library;
use crate::reactions::comments::CommentMark;
use crate::reactions::moments::{ReactionValue, TrackMoments};

const READS_OFF: Duration = Duration::from_secs(60);
const MAX_TALK_READS_BYTES: usize = 256 * 1024;

pub(crate) struct Talk {
    pub comments: HashMap<String, CommentMark>,
    pub moments: HashMap<String, TrackMoments>,
    pub values: Option<(Instant, Vec<ReactionValue>)>,
    reads: AgedMap<(String, Duration)>,
    next_read_expiry: Option<Instant>,
    used: HashMap<String, Instant>,
    reads_off_until: Option<Instant>,
}

impl Default for Talk {
    fn default() -> Self {
        Self {
            comments: HashMap::new(),
            moments: HashMap::new(),
            values: None,
            reads: AgedMap::new(MAX_TALK_READS_BYTES, None),
            next_read_expiry: None,
            used: HashMap::new(),
            reads_off_until: None,
        }
    }
}

impl Talk {
    pub fn reads_off(&self) -> bool {
        self.reads_off_until
            .is_some_and(|until| Instant::now() < until)
    }

    pub fn use_track(&mut self, track: &str) {
        self.used.insert(track.to_string(), Instant::now());
    }

    pub fn moments_of(&mut self, track: &str) -> &mut TrackMoments {
        self.moments.entry(track.to_string()).or_default()
    }

    pub fn claim_read(&mut self, track: &str, key: &str, fresh: Duration) -> bool {
        let now = Instant::now();
        if self.next_read_expiry.is_some_and(|exp| now >= exp) {
            self.prune_reads(now);
        }
        if self
            .reads
            .get(key)
            .is_some_and(|((_, ttl), at)| now.saturating_duration_since(at) < *ttl)
        {
            return false;
        }
        let had = self.reads.len();
        self.reads
            .insert(key.to_string(), (track.to_string(), fresh), now);
        if self.reads.len() <= had {
            self.refresh_read_expiry();
        } else {
            let exp = now + fresh;
            self.next_read_expiry = Some(self.next_read_expiry.map_or(exp, |cur| cur.min(exp)));
        }
        true
    }

    pub fn drop_read(&mut self, key: &str) {
        self.reads.remove(key);
    }

    fn prune_reads(&mut self, now: Instant) {
        self.reads
            .retain(|_, (_, ttl), at| now.saturating_duration_since(at) < *ttl);
        self.refresh_read_expiry();
    }

    fn refresh_read_expiry(&mut self) {
        self.next_read_expiry = self.reads.values().map(|((_, ttl), at)| at + *ttl).min();
    }

    fn evict(
        &mut self,
        now: Instant,
        keep: impl Fn(&str, Instant) -> bool,
    ) -> (Vec<String>, Vec<String>) {
        let gone: Vec<String> = self
            .used
            .iter()
            .filter(|(track, at)| !keep(track, **at))
            .map(|(track, _)| track.clone())
            .collect();
        for track in &gone {
            self.used.remove(track);
            self.moments.remove(track);
        }
        let comments: Vec<String> = self
            .comments
            .iter()
            .filter(|(_, mark)| gone.contains(&mark.track))
            .map(|(urn, _)| urn.clone())
            .collect();
        for urn in &comments {
            self.comments.remove(urn);
        }
        self.reads.retain(|_, (track, ttl), at| {
            !gone.contains(track) && now.saturating_duration_since(at) < *ttl
        });
        self.refresh_read_expiry();
        (gone, comments)
    }
}

impl Library {
    pub(crate) fn sweep_talk(&self, now: Instant) {
        let ttl = self.0.timing.talk_ttl;
        let held = self.held().clone();
        let (tracks, comments) = self.talk().evict(now, |track, at| {
            held.contains_key(track) || now.saturating_duration_since(at) < ttl
        });
        for track in tracks {
            self.0.moments.remove(&track);
        }
        for urn in comments {
            self.0.comment_likes.remove(&urn);
        }
    }

    pub(crate) fn forget_talk(&self) {
        *self.talk() = Talk::default();
        for urn in self.0.comment_likes.ids() {
            self.0.comment_likes.remove(&urn);
        }
        for track in self.0.moments.ids() {
            self.0.moments.remove(&track);
        }
    }

    pub(crate) fn refused(&self, error: &ApiError, write: bool) {
        let relink = match error.code().as_deref() {
            Some("mobile_not_linked") => false,
            Some("mobile_relink_required") => true,
            _ => return,
        };
        self.talk().reads_off_until = Some(Instant::now() + READS_OFF);
        if write {
            self.0.notice.emit(&LibraryNotice::LinkNeeded { relink });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reactions::comments::shift;
    use crate::reactions::moments::set_own;

    #[test]
    fn forgetting_clears_every_like_and_moment() {
        let mut talk = Talk::default();
        talk.use_track("t");
        shift(&mut talk.comments, "t", "c", true, 0);
        set_own(talk.moments_of("t"), 5, Some("sc:v:1f525"), 0);
        let (tracks, comments) = talk.evict(Instant::now(), |_, _| false);
        assert_eq!(tracks, vec!["t".to_string()]);
        assert_eq!(comments, vec!["c".to_string()]);
        assert!(talk.comments.is_empty() && talk.moments.is_empty());
    }

    #[test]
    fn a_track_kept_by_the_check_keeps_its_talk() {
        let mut talk = Talk::default();
        talk.use_track("t");
        shift(&mut talk.comments, "t", "c", true, 0);
        let (tracks, _) = talk.evict(Instant::now(), |track, _| track == "t");
        assert!(tracks.is_empty());
        assert!(talk.comments.contains_key("c"));
    }

    #[test]
    fn expired_reads_are_dropped_while_track_stays_warm() {
        let mut talk = Talk::default();
        talk.use_track("t");
        assert!(talk.claim_read("t", "old", Duration::from_millis(10)));
        std::thread::sleep(Duration::from_millis(25));
        assert!(talk.claim_read("t", "fresh", Duration::from_secs(60)));
        let (tracks, _) = talk.evict(Instant::now(), |track, _| track == "t");
        assert!(tracks.is_empty());
        assert!(!talk.reads.contains_key("old"));
        assert!(talk.reads.contains_key("fresh"));
    }
}

use crate::prefs::prefs;
use crate::{Player, TasteKind, TasteNote};
use sc_model::{Track, TrackAvailability};
use std::collections::{HashSet, VecDeque};
use std::sync::Arc;

mod arrange;
mod identity;
mod queue;
use arrange::arrange;
use identity::Song;

#[derive(Default, Clone)]
pub(crate) struct Profile {
    events: VecDeque<(Song, i32, bool)>,
    anchors: Vec<(Song, i32)>,
    history: HashSet<String>,
    unavailable: VecDeque<(String, std::time::Instant)>,
}

impl Profile {
    pub(crate) fn record(&mut self, note: &TasteNote, track: &Track) {
        let weight = match note.kind {
            TasteKind::Superlike => 14,
            TasteKind::Like => 9,
            TasteKind::Dislike => -18,
            TasteKind::FullPlay => 4,
            TasteKind::Skip if note.share.unwrap_or_default() < 0.2 => -10,
            TasteKind::Skip if note.share.unwrap_or_default() < 0.7 => -4,
            TasteKind::Skip => 0,
        };
        let heard = matches!(note.kind, TasteKind::FullPlay | TasteKind::Skip);
        let song = Song::new(track);
        if !heard {
            self.events
                .retain(|(old, _, played)| *played || old.id != song.id);
        }
        self.events.push_front((song, weight, heard));
        self.events.truncate(160);
    }

    pub(crate) fn unavailable(&mut self, urn: String) {
        self.unavailable.retain(|(id, _)| id != &urn);
        self.unavailable
            .push_front((urn, std::time::Instant::now()));
        self.unavailable.truncate(64);
    }

    pub(crate) fn retain_reactions(&mut self, active: &HashSet<String>, positive: bool) {
        self.events.retain(|(song, weight, heard)| {
            *heard || (*weight > 0) != positive || active.contains(&song.id)
        });
    }
    fn score(&self, song: &Song) -> Option<i32> {
        if self.history.contains(&song.id)
            || self.unavailable.iter().any(|(id, at)| {
                id == &song.id && at.elapsed() < std::time::Duration::from_secs(300)
            })
        {
            return None;
        }
        let mut affinity = 0;
        let mut genre = 0;
        let mut tag = 0;
        let mut lang_total = 0;
        let mut lang_match = 0;
        let mut versions = 0;
        for (seed, w) in &self.anchors {
            if seed.artist == song.artist {
                affinity += w;
            }
            if song.genre.is_some() && song.genre == seed.genre {
                genre += 1;
            }
            if song.tag.is_some() && song.tag == seed.tag {
                tag += 1;
            }
            if seed.version {
                versions += 1;
            }
            if seed.language.is_some() {
                lang_total += w;
                if seed.language == song.language {
                    lang_match += w;
                }
            }
        }
        affinity = affinity.min(14) + genre.min(4) + tag.min(3);
        if self.anchors.len() >= 6 && lang_total >= 12 && song.language.is_some() {
            affinity += ((lang_match * 14) / lang_total) - 7;
        }
        if song.version && (self.anchors.is_empty() || versions * 4 < self.anchors.len()) {
            affinity -= 12;
        }

        for (i, (old, weight, heard)) in self.events.iter().enumerate() {
            if (*heard || *weight < 0) && song.matches(old) {
                return None;
            }
            let age = 1 + (i / 16) as i32;
            if old.artist == song.artist {
                affinity += weight / age;
            }
            if song.genre.is_some() && old.genre == song.genre {
                affinity += weight / (age * 3);
            }
            if song.tag.is_some() && old.tag == song.tag {
                affinity += weight / (age * 3);
            }
        }
        Some(affinity.clamp(-28, 26))
    }
}

impl Player {
    pub fn seed_wave(&self, anchors: Vec<(Track, i32)>, history: HashSet<String>) {
        let anchors = anchors
            .into_iter()
            .map(|(t, w)| (Song::new(&t), w))
            .collect();
        let mut inputs = self.inputs();
        let profile = Arc::make_mut(&mut inputs.profile);
        profile.anchors = anchors;
        profile.history = history;
    }

    pub fn reset_wave_profile(&self) {
        self.inputs().profile = Arc::default();
    }

    pub fn wave_picks(
        &self,
        tracks: Vec<Track>,
        exclude: &[Arc<Track>],
        artist_station: bool,
    ) -> Vec<Track> {
        let prefs = prefs(&self.0.app_store);
        let profile = self.inputs().profile.clone();
        let mut pool = Vec::new();
        for (i, track) in tracks.into_iter().enumerate() {
            if !eligible(&track) || !self.inputs().shown_wave(&track, prefs.soundwave_hide_liked) {
                continue;
            }
            let song = Song::new(&track);
            if !prefs.soundwave_languages.is_empty()
                && song.language.as_ref().is_some_and(|lang| {
                    !prefs
                        .soundwave_languages
                        .iter()
                        .any(|wanted| wanted.eq_ignore_ascii_case(lang))
                })
            {
                continue;
            }
            let Some(score) = profile.score(&song) else {
                continue;
            };
            let prior = score - i.min(48) as i32;
            pool.push((track, song, prior));
        }
        arrange(pool, exclude, artist_station)
    }
}

fn eligible(t: &Track) -> bool {
    !t.urn.trim().is_empty()
        && !t.title.trim().is_empty()
        && t.enrichment.as_ref().and_then(|e| e.availability) != Some(TrackAvailability::NotFound)
}

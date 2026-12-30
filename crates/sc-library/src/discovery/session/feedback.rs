use sc_api::Call;
use sc_player::{TasteKind, TasteNote};
use serde_json::json;

use super::{ClusterFeedback, LATE_SKIP_SHARE};
use crate::keys::ListKey;
use crate::library::{Library, lock};
use crate::pages::ClusterId;

impl Library {
    pub fn cluster_feedback(&self, cluster: ClusterId, urn: Option<&str>, kind: ClusterFeedback) {
        if let Some(urn) = urn {
            let mut waves = lock(&self.0.waves);
            if waves.clusters.len() >= 256 {
                waves.clusters.clear();
            }
            waves.clusters.insert(urn.to_string(), cluster);
        }
        let body = json!({ "clusterId": cluster.wire(), "type": kind });
        self.0
            .player
            .send_taste(Call::post("/recommendations/feedback").json(&body).quiet());
    }

    pub(crate) fn invalidate_wave(&self) {
        let active = {
            let mut waves = lock(&self.0.waves);
            if let Some(session) = waves.sessions.get_mut(&ListKey::HomeWave) {
                session.invalidate();
                session.latched
            } else {
                false
            }
        };
        if active {
            self.wave_tick();
        }
    }

    pub(crate) fn note_outcome(&self, note: &TasteNote) {
        let negative = note.kind == TasteKind::Dislike
            || (note.kind == TasteKind::Skip && note.share.unwrap_or(0.0) < LATE_SKIP_SHARE);
        let explicit = matches!(
            note.kind,
            TasteKind::Like | TasteKind::Superlike | TasteKind::Dislike
        );
        let positive = matches!(
            note.kind,
            TasteKind::Like | TasteKind::Superlike | TasteKind::FullPlay
        );
        let cluster = {
            let mut waves = lock(&self.0.waves);
            if negative || positive {
                for (key, session) in &mut waves.sessions {
                    let explicit_home = *key == ListKey::HomeWave && explicit;
                    if (!session.latched
                        && !explicit_home
                        && !matches!(key, ListKey::Moments { .. }))
                        || !session.owned.contains(&note.urn)
                        || session.decided.get(&note.urn) == Some(&positive)
                    {
                        continue;
                    }
                    session.decided.insert(note.urn.clone(), positive);
                    if positive {
                        session.positives += 1;
                    } else {
                        session.negatives += 1;
                    }
                }
            }
            waves.clusters.get(&note.urn).copied()
        };
        if let (TasteKind::FullPlay, Some(cluster)) = (note.kind, cluster) {
            self.cluster_feedback(cluster, None, ClusterFeedback::Complete);
        }
        if explicit {
            self.invalidate_wave();
            self.republish_feeds();
        }
    }
}

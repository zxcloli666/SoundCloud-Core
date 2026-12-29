use crate::{Action, Player, QueueContextKind, QueueOrigin};
use std::collections::HashSet;
use std::sync::Arc;

impl Player {
    pub fn rerank_home_wave(&self) {
        if !self.allowed(Action::Control) || self.inputs().director.is_some() {
            return;
        }
        let Some((revision, tracks, start, manual)) = self.read(|state| {
            let q = &state.queue;
            if q.context.as_ref()?.kind != QueueContextKind::Wave
                || q.shuffle
                || q.detached
                || q.reordered
            {
                return None;
            }
            let start = q.index? + 1;
            let manual = q
                .origins
                .iter()
                .filter(|(_, o)| **o == QueueOrigin::Added)
                .map(|(id, _)| id.clone())
                .collect::<HashSet<_>>();
            Some((q.rev, q.tracks.clone(), start, manual))
        }) else {
            return;
        };
        let Some(tail) = tracks.get(start..) else {
            return;
        };
        let automatic = tail
            .iter()
            .filter(|t| !manual.contains(&t.urn))
            .map(|t| t.as_ref().clone())
            .collect();
        let mut exclude = tracks[..start].to_vec();
        exclude.extend(tail.iter().filter(|t| manual.contains(&t.urn)).cloned());
        let mut picks = self
            .wave_picks(automatic, &exclude, false)
            .into_iter()
            .map(Arc::new);
        let next: Vec<_> = tail
            .iter()
            .filter_map(|track| {
                if manual.contains(&track.urn) {
                    Some(track.clone())
                } else {
                    picks.next()
                }
            })
            .collect();
        if tail.iter().map(|t| &t.urn).eq(next.iter().map(|t| &t.urn)) {
            return;
        }
        self.change(|state| {
            let q = &mut state.queue;
            if q.rev != revision {
                return;
            }
            q.tracks.truncate(start);
            q.tracks.extend(next);
            q.touch();
        });
    }
}

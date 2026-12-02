use std::collections::HashSet;

use sc_chat::ConvId;

use crate::chat::Chat;

impl Chat {
    pub(crate) fn publish_thread(&self, conv: ConvId) {
        let mut state = self.state();
        let (me, blocked) = {
            let status = self.0.status.borrow();
            (status.chat.user_id.clone(), status.blocked.clone())
        };
        let built = state
            .threads
            .get(&conv)
            .map(|thread| thread.build(me.as_deref(), &blocked));
        let Some(built) = built else {
            return;
        };
        self.publish_pictures(&mut state, conv, &built.media);
        let msgs = &self.0.slices.msgs;
        let prefix = format!("{conv}:");
        let mut kept = HashSet::new();
        for (client_id, view) in built.msgs {
            let key = format!("{conv}:{client_id}");
            if msgs.read(&key, |current| *current != view).unwrap_or(true) {
                msgs.set(&key, view);
            }
            kept.insert(key);
        }
        for key in msgs.ids() {
            if key.starts_with(&prefix) && !kept.contains(&key) {
                msgs.remove(&key);
            }
        }
        let threads = &self.0.slices.threads;
        let key = conv.to_string();
        if threads
            .read(&key, |current| *current != built.thread)
            .unwrap_or(true)
        {
            threads.set(&key, built.thread);
        }
        drop(state);
        self.publish_backdrop(conv);
    }

    pub(crate) fn unpublish_thread(&self, conv: ConvId) {
        let key = conv.to_string();
        let prefix = format!("{conv}:");
        let slices = &self.0.slices;
        slices.threads.remove(&key);
        slices.compose.remove(&key);
        slices.members.remove(&key);
        let mut state = self.state();
        if !state.backdrops.rooms.contains_key(&conv) {
            slices.backdrops.remove(&key);
        }
        self.drop_pictures(&mut state, conv);
        for key in slices.msgs.ids() {
            if key.starts_with(&prefix) {
                slices.msgs.remove(&key);
            }
        }
    }

    pub(crate) fn open_threads(&self) -> Vec<ConvId> {
        self.state().threads.keys().copied().collect()
    }
}

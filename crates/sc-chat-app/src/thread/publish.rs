use std::collections::HashSet;

use sc_chat::ConvId;

use crate::chat::Chat;

impl Chat {
    pub(crate) fn publish_thread(&self, conv: ConvId) {
        if !self.drawing() {
            return;
        }
        let mut state = self.state();
        let (me, blocked) = {
            let status = self.0.status.borrow();
            (status.chat.user_id.clone(), status.blocked.clone())
        };
        let room_mod = state.room_mods.contains(&conv);
        let built = state
            .threads
            .get(&conv)
            .map(|thread| thread.build(me.as_deref(), &blocked, room_mod));
        let Some(built) = built else {
            return;
        };
        for media_id in &built.webhook_avatars {
            state.media.insert(*media_id, conv);
        }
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
        let mut state = self.state();
        if state.threads.contains_key(&conv) {
            return;
        }
        let slices = &self.0.slices;
        slices.threads.remove(&key);
        slices.compose.remove(&key);
        slices.members.remove(&key);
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

    pub(crate) fn on_drawing_shown(&self) {
        self.republish_users();
        self.publish_typing();
        self.publish_public();
        self.republish_uploads();
        self.republish_storage();
        self.republish_drop();
        let (threads, embed_tabs, galleries, room_backdrops) = {
            let state = self.state();
            (
                state.threads.keys().copied().collect::<Vec<_>>(),
                state.embed_tabs.keys().copied().collect::<Vec<_>>(),
                state.galleries.keys().copied().collect::<Vec<_>>(),
                state.backdrops.rooms.keys().copied().collect::<Vec<_>>(),
            )
        };
        for conv in threads {
            self.publish_thread(conv);
            self.publish_compose(conv);
            self.publish_members(conv);
        }
        for conv in embed_tabs {
            self.publish_embeds_for(conv);
        }
        for conv in galleries {
            self.publish_gallery_for(conv);
        }
        self.pictures_resync();
        for conv in room_backdrops {
            self.publish_backdrop(conv);
        }
    }
}

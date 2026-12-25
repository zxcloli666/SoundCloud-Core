use std::collections::HashSet;

use crate::fetch::Page;
use crate::items::Item;
use crate::keys::ListKey;
use crate::library::Library;
use crate::query::Load;
use crate::reactions::{Marks, Reaction};

impl Library {
    pub(crate) fn seed(&self, key: &ListKey, load: Load, pages: &[Page]) {
        let before_disliked = self.disliked_count();
        let before_liked = self.liked_count();
        {
            let mut marks = self.marks();
            for (at, page) in pages.iter().enumerate() {
                for item in &page.items {
                    self.seed_item(&mut marks, key, item);
                }
                if *key == ListKey::Superlikes {
                    let complete = at == 0 && load != Load::More && page.next.is_none();
                    self.settle_superlikes(&mut marks, &page.items, complete);
                }
            }
        }
        if self.disliked_count() != before_disliked {
            self.push_disliked();
        }
        if self.liked_count() != before_liked {
            self.push_liked();
        }
    }

    fn seed_item(&self, marks: &mut Marks, key: &ListKey, item: &Item) {
        let urn = match item {
            Item::Track(track) => &track.urn,
            Item::Playlist(playlist) => &playlist.urn,
            Item::User(user) => &user.user.urn,
            Item::History(_)
            | Item::Extra(..)
            | Item::Comment(_)
            | Item::Urn(_)
            | Item::CatalogArtist(_)
            | Item::CatalogAlbum(_) => return,
        };
        if marks.is_touched(urn) {
            return;
        }
        let guarded = marks.writing.contains(urn) || marks.dropped.contains(urn);
        self.set_flags(marks, urn, |flags| {
            let superliked = flags.superliked;
            seed_flags(flags, key, item);
            if guarded {
                flags.superliked = superliked;
            }
        });
    }

    fn settle_superlikes(&self, marks: &mut Marks, items: &[Item], complete: bool) {
        let listed: HashSet<&str> = items.iter().map(Item::id).collect();
        let gone: Vec<String> = if complete {
            marks
                .flags
                .iter()
                .filter(|(urn, flags)| flags.superliked && !listed.contains(urn.as_str()))
                .map(|(urn, _)| urn.clone())
                .collect()
        } else {
            Vec::new()
        };
        let settle = |marks: &mut Marks, urn: &str, on: bool| {
            if marks.writing.contains(urn) || marks.dropped.contains(urn) {
                return;
            }
            self.set_flags(marks, urn, |flags| flags.superliked = on);
        };
        for urn in listed {
            settle(marks, urn, true);
        }
        for urn in gone {
            settle(marks, &urn, false);
        }
    }

    fn disliked_count(&self) -> usize {
        self.marks()
            .flags
            .values()
            .filter(|flags| flags.disliked)
            .count()
    }

    fn liked_count(&self) -> usize {
        self.marks()
            .flags
            .values()
            .filter(|flags| flags.liked || flags.superliked)
            .count()
    }
}

fn seed_flags(flags: &mut Reaction, key: &ListKey, item: &Item) {
    match item {
        Item::Track(track) => {
            if *key == ListKey::Likes || track.user_favorite == Some(true) {
                flags.liked = true;
            }
            if track.user_superlike == Some(true) {
                flags.superliked = true;
            }
            if *key == ListKey::Dislikes {
                flags.disliked = true;
            }
        }
        Item::Playlist(playlist) => {
            if *key == ListKey::LikedPlaylists || playlist.user_favorite == Some(true) {
                flags.liked = true;
            }
        }
        Item::User(_) => {
            if *key == ListKey::Followings {
                flags.followed = true;
            }
        }
        Item::History(_)
        | Item::Extra(..)
        | Item::Comment(_)
        | Item::Urn(_)
        | Item::CatalogArtist(_)
        | Item::CatalogAlbum(_) => {}
    }
}

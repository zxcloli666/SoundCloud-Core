use sc_api::Call;
use sc_rpc::RpcError;
use serde_json::json;

use crate::LibraryNotice;
use crate::edits::{Visibility, playlist_error};
use crate::keys::{ListKey, segment};
use crate::library::Library;

const ANSWERED: [u16; 2] = [404, 409];

impl Library {
    pub async fn playlist_details(
        &self,
        playlist: &str,
        title: &str,
        description: &str,
    ) -> Result<(), RpcError> {
        let title = title.trim().to_string();
        let path = format!("/playlists/{}", segment(playlist));
        let body = json!({ "playlist": { "title": title, "description": description } });
        self.write(Call::put(path).json(&body).silent(&ANSWERED))
            .await
            .map_err(|error| playlist_error(&error))?;
        let next_desc = (!description.is_empty()).then(|| description.to_string());
        self.0.entities.update_playlist(playlist, |entity| {
            entity.title = title.clone();
            entity.description = next_desc.clone();
        });
        self.guard_playlist_details(playlist, title.clone(), next_desc);
        self.0.notice.emit(&LibraryNotice::PlaylistRenamed {
            urn: playlist.to_string(),
            title,
        });
        self.playlist_lists_changed(playlist);
        Ok(())
    }

    pub async fn playlist_sharing(
        &self,
        playlist: &str,
        sharing: Visibility,
    ) -> Result<(), RpcError> {
        let path = format!("/playlists/{}/sharing", segment(playlist));
        self.write(Call::put(path).json(&json!({ "sharing": sharing.word() })))
            .await
            .map_err(|error| playlist_error(&error))?;
        self.0.entities.update_playlist(playlist, |entity| {
            entity.sharing = Some(sharing.word().to_string())
        });
        self.guard_playlist_sharing(playlist, sharing);
        self.playlist_lists_changed(playlist);
        Ok(())
    }

    pub async fn delete_playlist(&self, playlist: &str) -> Result<(), RpcError> {
        let path = format!("/playlists/{}", segment(playlist));
        self.write(Call::delete(path))
            .await
            .map_err(|error| playlist_error(&error))?;
        self.drop_playlist_guard(playlist);
        self.drop_everywhere(playlist);
        self.invalidate(|key| matches!(key, ListKey::MyPlaylists | ListKey::UserPlaylists { .. }));
        self.0.notice.emit(&LibraryNotice::PlaylistDeleted {
            urn: playlist.to_string(),
        });
        Ok(())
    }

    fn playlist_lists_changed(&self, playlist: &str) {
        self.invalidate(|key| match key {
            ListKey::Playlist { urn } => urn == playlist,
            ListKey::MyPlaylists | ListKey::UserPlaylists { .. } => true,
            _ => false,
        });
    }

    pub(crate) fn drop_everywhere(&self, urn: &str) {
        let keys: Vec<ListKey> = self
            .queries()
            .map
            .values()
            .filter(|query| query.items.iter().any(|item| item == urn))
            .map(|query| query.key.clone())
            .collect();
        for key in keys {
            self.patch_list(&key, |query| {
                query.items.retain(|item| item != urn);
                true
            });
        }
    }
}

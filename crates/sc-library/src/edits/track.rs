use sc_api::Call;
use sc_model::Sharing;
use sc_rpc::RpcError;
use serde::Deserialize;
use serde_json::json;
use ts_rs::TS;

use crate::edits::tags::format_tags;
use crate::edits::{Visibility, track_error};
use crate::keys::{ListKey, segment};
use crate::library::Library;

const ANSWERED: [u16; 1] = [404];

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct TrackDetails {
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub genre: String,
    #[serde(default)]
    pub tags: Vec<String>,
}

impl Library {
    pub async fn track_details(&self, track: &str, details: TrackDetails) -> Result<(), RpcError> {
        let tag_list = format_tags(&details.tags);
        let body = json!({ "track": {
            "title": details.title,
            "description": details.description,
            "genre": details.genre,
            "tag_list": tag_list,
        } });
        let path = format!("/tracks/{}", segment(track));
        self.write(Call::put(path).json(&body).silent(&ANSWERED))
            .await
            .map_err(|error| track_error(&error))?;
        self.guard_track_details(
            track,
            details.title.clone(),
            details.description.clone(),
            details.genre.clone(),
            tag_list.clone(),
        );
        self.0.entities.update_track(track, |entity| {
            entity.title = details.title;
            entity.description = Some(details.description);
            entity.genre = Some(details.genre);
            entity.tag_list = Some(tag_list);
        });
        self.track_lists_changed(track);
        Ok(())
    }

    pub async fn track_sharing(&self, track: &str, sharing: Visibility) -> Result<(), RpcError> {
        let path = format!("/tracks/{}/sharing", segment(track));
        self.write(Call::put(path).json(&json!({ "sharing": sharing.word() })))
            .await
            .map_err(|error| track_error(&error))?;
        let sharing = match sharing {
            Visibility::Public => Sharing::Public,
            Visibility::Private => Sharing::Private,
        };
        self.guard_track_sharing(track, sharing);
        self.0
            .entities
            .update_track(track, |entity| entity.sharing = Some(sharing));
        self.track_lists_changed(track);
        Ok(())
    }

    pub async fn delete_track(&self, track: &str) -> Result<(), RpcError> {
        let path = format!("/tracks/{}", segment(track));
        self.write(Call::delete(path).silent(&ANSWERED))
            .await
            .map_err(|error| track_error(&error))?;
        self.drop_track_guard(track);
        self.drop_everywhere(track);
        self.invalidate(|key| {
            matches!(
                key,
                ListKey::UserTracks { .. }
                    | ListKey::UserPopular { .. }
                    | ListKey::UserLikes { .. }
            )
        });
        Ok(())
    }

    fn track_lists_changed(&self, track: &str) {
        self.refresh_player_copies(&[track.to_string()]);
        self.invalidate(|key| match key {
            ListKey::Track { urn } => urn == track,
            ListKey::UserTracks { .. } | ListKey::UserPopular { .. } => true,
            _ => false,
        });
    }
}

use std::fmt;

use sc_model::Track;
use serde::Deserialize;
use ts_rs::TS;

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct ImportDetectArg {
    pub input: String,
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct ImportTextArg {
    pub text: String,
}

#[derive(Clone, Default, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct ImportYmLibraryArg {
    #[serde(default)]
    #[ts(optional)]
    pub token: Option<String>,
}

impl fmt::Debug for ImportYmLibraryArg {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ImportYmLibraryArg")
            .field("has_token", &self.token.is_some())
            .finish()
    }
}

#[derive(Clone, Default, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct ImportSpotifyLibraryArg {
    #[serde(default)]
    #[ts(optional)]
    pub token: Option<String>,
}

impl fmt::Debug for ImportSpotifyLibraryArg {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ImportSpotifyLibraryArg")
            .field("has_token", &self.token.is_some())
            .finish()
    }
}

#[derive(Clone, Default, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct ImportVkLibraryArg {
    #[serde(default)]
    #[ts(optional)]
    pub token: Option<String>,
}

impl fmt::Debug for ImportVkLibraryArg {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ImportVkLibraryArg")
            .field("has_token", &self.token.is_some())
            .finish()
    }
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct ImportFindTracksArg {
    pub query: String,
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct ImportSetMatchArg {
    pub position: usize,
    #[serde(default)]
    #[ts(optional)]
    pub track_urn: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub track: Option<Track>,
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct ImportIdArg {
    pub id: String,
}

#[derive(Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct ImportSyncEnableArg {
    pub history_id: String,
    #[serde(default)]
    #[ts(optional)]
    pub token: Option<String>,
}

impl fmt::Debug for ImportSyncEnableArg {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ImportSyncEnableArg")
            .field("history_id", &self.history_id)
            .field("has_token", &self.token.is_some())
            .finish()
    }
}

#[derive(Clone, Deserialize, TS)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub struct ImportSyncReconnectArg {
    pub id: String,
    pub token: String,
}

impl fmt::Debug for ImportSyncReconnectArg {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ImportSyncReconnectArg")
            .field("id", &self.id)
            .finish()
    }
}

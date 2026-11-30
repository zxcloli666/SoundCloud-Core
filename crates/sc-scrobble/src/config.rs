use std::time::Duration;

#[derive(Clone)]
pub struct LastfmKeys {
    pub key: String,
    pub secret: String,
}

#[derive(Clone)]
pub struct Endpoints {
    pub lastfm_api: String,
    pub lastfm_auth_page: String,
    pub listenbrainz_api: String,
    pub listenbrainz_site: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            lastfm_api: "https://ws.audioscrobbler.com/2.0/".into(),
            lastfm_auth_page: "https://www.last.fm/api/auth/".into(),
            listenbrainz_api: "https://api.listenbrainz.org/1".into(),
            listenbrainz_site: "https://listenbrainz.org/user".into(),
        }
    }
}

#[derive(Clone, Copy)]
pub struct Timing {
    pub first_flush: Duration,
    pub flush_every: Duration,
    pub auth_poll: Duration,
    pub auth_timeout: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            first_flush: Duration::from_secs(20),
            flush_every: Duration::from_secs(120),
            auth_poll: Duration::from_secs(3),
            auth_timeout: Duration::from_secs(300),
        }
    }
}

#[derive(Clone, Default)]
pub struct ScrobbleConfig {
    pub lastfm: Option<LastfmKeys>,
    pub endpoints: Endpoints,
    pub timing: Timing,
}

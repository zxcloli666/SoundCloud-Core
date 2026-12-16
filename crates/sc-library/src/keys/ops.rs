use super::{ListKey, MIN_QUERY};

impl ListKey {
    pub fn normal(self) -> Self {
        match self {
            Self::SearchTracks { mode, q, user } => Self::SearchTracks {
                mode,
                q: q.trim().to_owned(),
                user,
            },
            Self::SearchPlaylists { q, user } => Self::SearchPlaylists {
                q: q.trim().to_owned(),
                user,
            },
            Self::SearchStrip { source, kind, q } => Self::SearchStrip {
                source,
                kind,
                q: q.trim().to_owned(),
            },
            Self::SearchLyrics { q } => Self::SearchLyrics {
                q: q.trim().to_owned(),
            },
            Self::SearchWave { mode, q } => Self::SearchWave {
                mode,
                q: q.trim().to_owned(),
            },
            Self::DiscoverArtists { sort, tag, q } => Self::DiscoverArtists {
                sort,
                tag: tag.filter(|tag| !tag.is_empty() && tag != "all"),
                q: discover_query(q),
            },
            Self::DiscoverAlbums { sort, kind, q } => Self::DiscoverAlbums {
                sort,
                kind,
                q: discover_query(q),
            },
            other => other,
        }
    }

    pub(crate) fn query(&self) -> Option<&str> {
        match self {
            Self::SearchTracks { q, .. }
            | Self::SearchPlaylists { q, .. }
            | Self::SearchStrip { q, .. }
            | Self::SearchLyrics { q }
            | Self::SearchWave { q, .. } => Some(q),
            _ => None,
        }
    }

    pub(crate) fn wave_seed(&self) -> Option<sc_player::WaveSeed> {
        use sc_player::WaveSeed;
        match self {
            Self::HomeWave | Self::Moments { .. } | Self::MomentsTeaser => Some(WaveSeed::User),
            Self::SimilarWave { urn } => Some(WaveSeed::Track(urn.clone())),
            Self::ArtistWave { id } => Some(WaveSeed::Artist(id.clone())),
            _ => None,
        }
    }

    pub(crate) fn feed(&self) -> bool {
        matches!(
            self,
            Self::DiscoverFeed
                | Self::Related { .. }
                | Self::HomeWave
                | Self::SimilarWave { .. }
                | Self::ArtistWave { .. }
                | Self::Moments { .. }
                | Self::MomentsTeaser
                | Self::SearchWave { .. }
                | Self::Releases
        )
    }

    pub(crate) fn tasteful(&self) -> bool {
        matches!(
            self,
            Self::HomeWave
                | Self::SimilarWave { .. }
                | Self::ArtistWave { .. }
                | Self::Moments { .. }
                | Self::MomentsTeaser
                | Self::SearchWave { .. }
        )
    }
}

fn discover_query(q: Option<String>) -> Option<String> {
    let q = q?;
    let trimmed = q.trim();
    (trimmed.chars().count() >= MIN_QUERY).then(|| trimmed.to_owned())
}

use url::Url;

use crate::meta::PlaybackQuality;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bases {
    pub api: String,
    pub api_star: String,
    pub stream: String,
    pub stream_star: String,
    pub storage: String,
    pub storage_star: String,
}

impl Default for Bases {
    fn default() -> Self {
        let service = |label: &str| format!("https://{label}.scnative.dev");
        Self {
            api: service("api"),
            api_star: service("api-star"),
            stream: service("stream"),
            stream_star: service("stream-star"),
            storage: service("storage"),
            storage_star: service("storage-star"),
        }
    }
}

fn unique(urls: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut seen = Vec::new();
    for url in urls {
        if !seen.contains(&url) {
            seen.push(url);
        }
    }
    seen
}

impl Bases {
    pub fn storage_urls(&self, urn: &str, premium: bool) -> Vec<String> {
        let file = format!("{}.m4a", urn.replace(':', "_"));
        let bases = if premium {
            vec![&self.storage_star, &self.storage]
        } else {
            vec![&self.storage]
        };
        unique(bases.into_iter().map(|base| format!("{base}/{file}")))
    }

    pub fn stream_urls(&self, urn: &str, quality: PlaybackQuality, premium: bool) -> Vec<String> {
        let bases = if premium {
            vec![&self.api_star, &self.api]
        } else {
            vec![&self.api]
        };
        let hq = if quality == PlaybackQuality::Sq {
            ""
        } else {
            "hq=true&"
        };
        let id = encode(urn);
        unique(
            bases
                .into_iter()
                .map(|base| format!("{base}/tracks/{id}/stream?{hq}quality={}", quality.label())),
        )
    }

    pub fn download_urls(&self, urn: &str, premium: bool) -> Vec<String> {
        let bases = if premium {
            vec![&self.stream_star, &self.stream]
        } else {
            vec![&self.stream]
        };
        let id = encode(urn);
        unique(
            bases
                .into_iter()
                .map(|base| format!("{base}/download/{id}")),
        )
    }

    pub fn resolve_urls(&self, url: &str) -> Vec<String> {
        let target: String = url::form_urlencoded::byte_serialize(url.as_bytes()).collect();
        unique(
            [&self.stream_star, &self.stream]
                .into_iter()
                .map(|base| format!("{base}/resolve?url={target}")),
        )
    }
}

fn encode(urn: &str) -> String {
    urn.replace(':', "%3A")
}

pub(crate) fn tier_url(url: &str, tier: PlaybackQuality) -> String {
    let Ok(mut parsed) = Url::parse(url) else {
        return url.to_string();
    };
    let kept: Vec<(String, String)> = parsed
        .query_pairs()
        .filter(|(key, _)| key != "hq" && key != "quality")
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect();
    {
        let mut query = parsed.query_pairs_mut();
        query.clear();
        for (key, value) in &kept {
            query.append_pair(key, value);
        }
        if tier.rank() > PlaybackQuality::Sq.rank() {
            query.append_pair("hq", "true");
        }
        query.append_pair("quality", tier.label());
    }
    parsed.to_string()
}

pub(crate) fn quality_from_url(url: &str) -> PlaybackQuality {
    let Ok(parsed) = Url::parse(url) else {
        return PlaybackQuality::Sq;
    };
    let asked = parsed
        .query_pairs()
        .find(|(key, _)| key == "quality")
        .and_then(|(_, value)| PlaybackQuality::parse(&value));
    let hq = parsed
        .query_pairs()
        .any(|(key, value)| key == "hq" && value == "true");
    match asked {
        Some(tier) => tier,
        None if hq => PlaybackQuality::Hq,
        None => PlaybackQuality::Sq,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tier_replaces_whatever_quality_the_url_carried() {
        let base = "https://api.example/tracks/soundcloud%3Atracks%3A1/stream?hq=true";
        let uq = tier_url(base, PlaybackQuality::Uq);
        assert_eq!(
            uq,
            "https://api.example/tracks/soundcloud%3Atracks%3A1/stream?hq=true&quality=uq"
        );
        assert_eq!(quality_from_url(&uq).label(), "uq");
        let sq = tier_url(&uq, PlaybackQuality::Sq);
        assert_eq!(
            sq,
            "https://api.example/tracks/soundcloud%3Atracks%3A1/stream?quality=sq"
        );
        assert_eq!(quality_from_url(base).label(), "hq");
    }

    #[test]
    fn a_free_session_asks_main_only_and_a_premium_one_asks_star_first() {
        let bases = Bases::default();
        let urn = "soundcloud:tracks:5";
        assert_eq!(
            bases.stream_urls(urn, PlaybackQuality::Sq, false),
            ["https://api.scnative.dev/tracks/soundcloud%3Atracks%3A5/stream?quality=sq"]
        );
        assert_eq!(
            bases.stream_urls(urn, PlaybackQuality::Hq, true),
            [
                "https://api-star.scnative.dev/tracks/soundcloud%3Atracks%3A5/stream?hq=true&quality=hq",
                "https://api.scnative.dev/tracks/soundcloud%3Atracks%3A5/stream?hq=true&quality=hq",
            ]
        );
        assert_eq!(
            bases.download_urls(urn, true),
            [
                "https://stream-star.scnative.dev/download/soundcloud%3Atracks%3A5",
                "https://stream.scnative.dev/download/soundcloud%3Atracks%3A5",
            ]
        );
        assert_eq!(
            bases.storage_urls(urn, false),
            ["https://storage.scnative.dev/soundcloud_tracks_5.m4a"]
        );
        assert_eq!(bases.storage_urls(urn, true).len(), 2);
        assert_eq!(
            bases.resolve_urls("https://soundcloud.com/a/b?in=c"),
            [
                "https://stream-star.scnative.dev/resolve?url=https%3A%2F%2Fsoundcloud.com%2Fa%2Fb%3Fin%3Dc",
                "https://stream.scnative.dev/resolve?url=https%3A%2F%2Fsoundcloud.com%2Fa%2Fb%3Fin%3Dc",
            ]
        );
    }

    #[test]
    fn equal_bases_do_not_repeat_a_url() {
        let one = "https://one.test".to_string();
        let bases = Bases {
            api: one.clone(),
            api_star: one.clone(),
            stream: one.clone(),
            stream_star: one.clone(),
            storage: one.clone(),
            storage_star: one,
        };
        assert_eq!(bases.download_urls("soundcloud:tracks:1", true).len(), 1);
        assert_eq!(bases.storage_urls("soundcloud:tracks:1", true).len(), 1);
        assert_eq!(bases.resolve_urls("https://soundcloud.com/a").len(), 1);
    }
}

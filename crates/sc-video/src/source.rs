use sc_net::edge;
use sha2::{Digest, Sha256};
use url::Url;

const STORAGE: [&str; 2] = ["storage", "storage-star"];
const PREFIX: &str = "/video/";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum SourceRule {
    #[default]
    Storage,
    Origin(String),
}

impl SourceRule {
    pub fn check(&self, raw: &str) -> Result<Url, String> {
        let url = Url::parse(raw).map_err(|_| "video url: not a url".to_string())?;
        if !url.username().is_empty() || url.password().is_some() {
            return Err("video url: port or login".into());
        }
        if url.query().is_some() || url.fragment().is_some() {
            return Err("video url: query".into());
        }
        match self {
            Self::Storage => {
                if url.scheme() != "https" {
                    return Err("video url: not https".into());
                }
                if url.port().is_some() {
                    return Err("video url: port or login".into());
                }
                if !edge::label_of(raw).is_some_and(|label| STORAGE.contains(&label)) {
                    return Err("video url: not our storage".into());
                }
            }
            Self::Origin(base) => {
                let allowed = Url::parse(base)
                    .map_err(|_| "video url: invalid allowed origin".to_string())?;
                if url.scheme() != allowed.scheme()
                    || url.host_str() != allowed.host_str()
                    || url.port_or_known_default() != allowed.port_or_known_default()
                {
                    return Err("video url: not our storage".into());
                }
            }
        }
        let name = url.path().strip_prefix(PREFIX).unwrap_or_default();
        if name.is_empty() || name.contains('/') {
            return Err("video url: not a video path".into());
        }
        Ok(url)
    }
}

pub fn file_name(url: &str) -> String {
    format!("{}.mp4", hex::encode(Sha256::digest(url.as_bytes())))
}

pub fn is_file_name(name: &str) -> bool {
    name.strip_suffix(".mp4")
        .is_some_and(|hash| hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()))
}

pub fn route_url(name: &str) -> String {
    format!("/m/{}/{name}", crate::types::VIDEO_ROUTE)
}

#[cfg(test)]
mod tests {
    use super::{SourceRule, file_name, is_file_name};

    #[test]
    fn storage_urls_pass_and_foreign_ones_fail() {
        let rule = SourceRule::Storage;
        assert!(
            rule.check("https://storage.scnative.dev/video/123-1.mp4")
                .is_ok()
        );
        assert!(
            rule.check("https://storage-star.scnative.dev/video/123-2.mp4")
                .is_ok()
        );
        assert!(rule.check("https://evil.example/video/1-1.mp4").is_err());
        assert!(
            rule.check("https://api.scnative.dev/video/1-1.mp4")
                .is_err()
        );
        assert!(
            rule.check("http://storage.scnative.dev/video/1-1.mp4")
                .is_err()
        );
        assert!(
            rule.check("https://storage.scnative.dev:8443/video/1-1.mp4")
                .is_err()
        );
        assert!(
            rule.check("https://user:pass@storage.scnative.dev/video/1-1.mp4")
                .is_err()
        );
        assert!(
            rule.check("https://storage.scnative.dev/audio/1.mp3")
                .is_err()
        );
        assert!(rule.check("https://storage.scnative.dev/video/").is_err());
        assert!(
            rule.check("https://storage.scnative.dev/video/a/b.mp4")
                .is_err()
        );
        assert!(
            rule.check("https://storage.scnative.dev/video/../audio/1.mp3")
                .is_err()
        );
        assert!(
            rule.check("https://storage.scnative.dev/video/1-1.mp4?x=1")
                .is_err()
        );
    }

    #[test]
    fn file_names_are_valid_hex_mp4() {
        let name = file_name("https://storage.scnative.dev/video/1-1.mp4");
        assert!(is_file_name(&name));
        assert_ne!(
            name,
            file_name("https://storage.scnative.dev/video/1-2.mp4")
        );
        assert!(!is_file_name("../x.mp4"));
        assert!(!is_file_name(&format!("{}.part", "a".repeat(64))));
    }
}

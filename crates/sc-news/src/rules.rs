use std::cmp::Ordering;

use chrono::{DateTime, SecondsFormat, Utc};
use sc_i18n::Lang;
use url::Url;

pub use crate::rules_ids::{
    is_action_id, is_entity_id, is_git_rev, is_hex_color, is_host_id, is_news_id, is_playlist_urn,
    is_room_code, is_served_media_name, is_sha256, is_theme_id, is_track_urn, is_user_urn, is_uuid,
    media_ext,
};

pub const INDEX_MAX_BYTES: usize = 1_048_576;
pub const MEDIA_MAX_BYTES: usize = 1_048_576;
pub const MEDIA_TOTAL_BYTES: usize = 3_145_728;
pub const MEDIA_MAX_SIDE: u32 = 4096;
pub const MEDIA_COUNT_CHAT: usize = 4;
pub const MEDIA_COUNT_ANNOUNCE: usize = 1;
pub const MEDIA_COUNT_BANNER: usize = 0;
pub const ACTIONS_COUNT_BANNER: usize = 1;
pub const ACTIONS_COUNT_DEFAULT: usize = 3;
pub const URL_MAX_CHARS: usize = 2048;

pub const TITLE_MAX_CHARS: usize = 80;
pub const SUMMARY_MAX_CHARS: usize = 160;
pub const BODY_MAX_CHARS: usize = 4000;
pub const BANNER_BODY_MAX_CHARS: usize = 200;
pub const BADGE_MAX_CHARS: usize = 24;
pub const ALT_MAX_CHARS: usize = 160;
pub const LABEL_MAX_CHARS: usize = 32;

pub const NEWS_LANGS: [Lang; 11] = Lang::ALL;
pub const NEWS_OS: [&str; 5] = ["windows", "macos", "linux", "android", "ios"];
pub const NEWS_ACCENTS: [&str; 6] = ["violet", "amber", "sky", "emerald", "rose", "neutral"];
pub const NEWS_LIBRARY_SECTIONS: [&str; 6] = [
    "likes",
    "playlists",
    "albums",
    "followings",
    "history",
    "releases",
];

pub fn normalize_cluster(raw: &str) -> Option<&'static str> {
    match raw {
        "wave" => Some("wave"),
        "essence" => Some("essence"),
        "vibe" => Some("vibe"),
        "neighbors" => Some("neighbors"),
        "deep" => Some("deep"),
        "for_you" | "forYou" => Some("for_you"),
        "top_artists" | "topArtists" => Some("top_artists"),
        "adjacent" => Some("adjacent"),
        "fresh_drops" | "freshDrops" => Some("fresh_drops"),
        "same_vibe" | "sameVibe" => Some("same_vibe"),
        "deep_cuts" | "deepCuts" => Some("deep_cuts"),
        "same_artist" | "sameArtist" => Some("same_artist"),
        "featured_with" | "featuredWith" => Some("featured_with"),
        "fans_also" | "fansAlso" => Some("fans_also"),
        "discover" => Some("discover"),
        _ => None,
    }
}

pub fn parse_lang_key(key: &str) -> Option<Lang> {
    match key {
        "en" => Some(Lang::En),
        "ru" => Some(Lang::Ru),
        "tr" => Some(Lang::Tr),
        "ko" => Some(Lang::Ko),
        "pt" => Some(Lang::Pt),
        "es" => Some(Lang::Es),
        "fr" => Some(Lang::Fr),
        "uk" => Some(Lang::Uk),
        "de" => Some(Lang::De),
        "ar" => Some(Lang::Ar),
        "zh" => Some(Lang::Zh),
        _ => None,
    }
}

pub fn is_accent(s: &str) -> bool {
    NEWS_ACCENTS.contains(&s) || is_hex_color(s)
}

pub fn is_semver(s: &str) -> bool {
    let mut parts = s.split('.');
    let (Some(major), Some(minor), Some(patch)) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    parts.next().is_none()
        && is_semver_part(major)
        && is_semver_part(minor)
        && is_semver_part(patch)
}

pub fn normalize_app_version(raw: &str) -> Option<&str> {
    let core = raw.split(['-', '+']).next()?;
    is_semver(core).then_some(core)
}

pub fn compare_versions(a: &str, b: &str) -> Ordering {
    let mut left = a.split('.');
    let mut right = b.split('.');
    for _ in 0..3 {
        let x = left.next().unwrap_or("");
        let y = right.next().unwrap_or("");
        match x.len().cmp(&y.len()) {
            Ordering::Equal => match x.cmp(y) {
                Ordering::Equal => continue,
                ord => return ord,
            },
            ord => return ord,
        }
    }
    Ordering::Equal
}

pub fn is_clean_text(text: &str, max_chars: usize) -> bool {
    let count = text.chars().count();
    (1..=max_chars).contains(&count)
        && text == text.trim()
        && !text.chars().any(is_unsafe_text_char)
}

pub fn is_clean_body(text: &str, max_chars: usize) -> bool {
    let count = text.chars().count();
    (1..=max_chars).contains(&count)
        && text == text.trim()
        && !text.chars().any(|c| c != '\n' && is_unsafe_text_char(c))
}

pub fn parse_rfc3339_ms(text: &str) -> Option<u64> {
    let bytes = text.as_bytes();
    if bytes.len() != 20
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || bytes[10] != b'T'
        || bytes[13] != b':'
        || bytes[16] != b':'
        || bytes[19] != b'Z'
    {
        return None;
    }
    let dt = DateTime::parse_from_rfc3339(text).ok()?.with_timezone(&Utc);
    if dt.to_rfc3339_opts(SecondsFormat::Secs, true) != text {
        return None;
    }
    u64::try_from(dt.timestamp_millis()).ok()
}

pub fn is_http_url(value: &str) -> bool {
    if !is_clean_text(value, URL_MAX_CHARS) || value.chars().any(char::is_whitespace) {
        return false;
    }
    if !(value.starts_with("http://") || value.starts_with("https://")) {
        return false;
    }
    let Ok(parsed) = Url::parse(value) else {
        return false;
    };
    matches!(parsed.scheme(), "http" | "https")
        && parsed.host_str().is_some_and(|host| !host.is_empty())
        && parsed.username().is_empty()
        && parsed.password().is_none()
}

fn is_semver_part(part: &str) -> bool {
    if part == "0" {
        return true;
    }
    let bytes = part.as_bytes();
    !bytes.is_empty() && bytes[0] != b'0' && bytes.iter().all(|b| b.is_ascii_digit())
}

fn is_unsafe_text_char(c: char) -> bool {
    let code = c as u32;
    c.is_control()
        || matches!(
            code,
            0x00ad
                | 0x0600..=0x0605
                | 0x061c
                | 0x06dd
                | 0x070f
                | 0x0890..=0x0891
                | 0x08e2
                | 0x180e
                | 0x200b..=0x200f
                | 0x2028..=0x202e
                | 0x2060..=0x2064
                | 0x2066..=0x206f
                | 0xfeff
                | 0xfff9..=0xfffb
                | 0x110bd
                | 0x110cd
                | 0x13430..=0x1343f
                | 0x1bca0..=0x1bca3
                | 0x1d173..=0x1d17a
                | 0xe0001
                | 0xe0020..=0xe007f
        )
}

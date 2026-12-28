pub fn is_news_id(s: &str) -> bool {
    let bytes = s.as_bytes();
    if !(4..=64).contains(&bytes.len()) || s == "tools" || s == "schema" {
        return false;
    }
    is_lower_alnum(bytes[0])
        && is_lower_alnum(bytes[bytes.len() - 1])
        && bytes.iter().all(|&b| is_lower_alnum(b) || b == b'-')
}

pub fn is_theme_id(s: &str) -> bool {
    let bytes = s.as_bytes();
    if !(3..=32).contains(&bytes.len()) || s == "tools" {
        return false;
    }
    is_lower_alnum(bytes[0])
        && is_lower_alnum(bytes[bytes.len() - 1])
        && bytes.iter().all(|&b| is_lower_alnum(b) || b == b'-')
}

pub fn is_action_id(s: &str) -> bool {
    let bytes = s.as_bytes();
    if bytes.is_empty() || bytes.len() > 32 {
        return false;
    }
    is_lower_alnum(bytes[0]) && bytes.iter().all(|&b| is_lower_alnum(b) || b == b'-')
}

pub fn is_media_ext(ext: &str) -> bool {
    matches!(ext, "webp" | "png" | "jpg" | "jpeg" | "avif" | "gif")
}

pub fn media_ext(path: &str) -> Option<&str> {
    let (_, ext) = path.rsplit_once('.')?;
    is_media_ext(ext).then_some(ext)
}

pub fn is_media_path(s: &str) -> bool {
    let Some(name) = s.strip_prefix("media/") else {
        return false;
    };
    let Some((stem, ext)) = name.rsplit_once('.') else {
        return false;
    };
    if !is_media_ext(ext) || stem.is_empty() || stem.len() > 48 {
        return false;
    }
    let bytes = stem.as_bytes();
    is_lower_alnum(bytes[0])
        && bytes
            .iter()
            .all(|&b| is_lower_alnum(b) || b == b'_' || b == b'-')
}

pub fn is_served_media_name(name: &str) -> bool {
    let Some((stem, ext)) = name.rsplit_once('.') else {
        return false;
    };
    is_sha256(stem) && is_media_ext(ext)
}

pub fn is_sha256(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(is_lower_hex)
}

pub fn is_git_rev(s: &str) -> bool {
    s.len() == 40 && s.bytes().all(is_lower_hex)
}

pub fn is_hex_color(s: &str) -> bool {
    s.len() == 7 && s.as_bytes()[0] == b'#' && s.as_bytes()[1..].iter().copied().all(is_lower_hex)
}

pub fn is_track_urn(s: &str) -> bool {
    s.strip_prefix("soundcloud:tracks:")
        .is_some_and(is_positive_digits)
}

pub fn is_playlist_urn(s: &str) -> bool {
    if let Some(rest) = s.strip_prefix("soundcloud:playlists:") {
        return is_positive_digits(rest);
    }
    if let Some(rest) = s.strip_prefix("soundcloud:system-playlists:") {
        return (1..=64).contains(&rest.len())
            && rest
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'_' | b'-'));
    }
    false
}

pub fn is_user_urn(s: &str) -> bool {
    if let Some(rest) = s.strip_prefix("soundcloud:users:") {
        return is_positive_digits(rest);
    }
    if let Some(rest) = s.strip_prefix("scd:users:scd_") {
        return is_positive_digits(rest);
    }
    false
}

pub fn is_entity_id(s: &str) -> bool {
    let bytes = s.as_bytes();
    (1..=64).contains(&bytes.len())
        && bytes[0].is_ascii_alphanumeric()
        && bytes
            .iter()
            .all(|&b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

pub fn is_room_code(s: &str) -> bool {
    (3..=32).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

pub fn is_host_id(s: &str) -> bool {
    let bytes = s.as_bytes();
    (1..=64).contains(&bytes.len())
        && bytes[0].is_ascii_alphanumeric()
        && bytes
            .iter()
            .all(|&b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b':' | b'-'))
}

pub fn is_uuid(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 36 || b[8] != b'-' || b[13] != b'-' || b[18] != b'-' || b[23] != b'-' {
        return false;
    }
    b.iter()
        .enumerate()
        .all(|(i, &ch)| matches!(i, 8 | 13 | 18 | 23) || is_lower_hex(ch))
}

fn is_lower_alnum(b: u8) -> bool {
    b.is_ascii_lowercase() || b.is_ascii_digit()
}

fn is_lower_hex(b: u8) -> bool {
    b.is_ascii_digit() || (b'a'..=b'f').contains(&b)
}

fn is_positive_digits(s: &str) -> bool {
    let bytes = s.as_bytes();
    !bytes.is_empty() && bytes[0] != b'0' && bytes.iter().all(|b| b.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::is_user_urn;

    #[test]
    fn user_urn_accepts_soundcloud_and_native_ids() {
        assert!(is_user_urn("soundcloud:users:1053353218"));
        assert!(is_user_urn("scd:users:scd_797234056932213"));
    }

    #[test]
    fn user_urn_rejects_malformed_ids() {
        for bad in [
            "",
            "soundcloud:users:",
            "soundcloud:users:0",
            "soundcloud:users:01",
            "soundcloud:users:scd_1",
            "scd:users:",
            "scd:users:797234056932213",
            "scd:users:scd_",
            "scd:users:scd_0",
            "scd:users:scd_01",
            "scd:users:scd_abc",
        ] {
            assert!(!is_user_urn(bad), "{bad:?}");
        }
    }
}

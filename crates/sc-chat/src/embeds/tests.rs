use super::{clean, link, validate};
use crate::contracts::{Embed, EmbedKind};

fn user_embed(urn: &str, artwork_url: Option<&str>) -> Embed {
    Embed {
        kind: EmbedKind::User,
        urn: urn.into(),
        permalink: String::new(),
        secret_token: None,
        title: "Native User".into(),
        artist: None,
        artwork_url: artwork_url.map(str::to_owned),
        duration_ms: None,
        at_ms: None,
        tracks: Vec::new(),
        room: None,
    }
}

#[test]
fn urn_accepts_soundcloud_and_native_user_urns() {
    assert_eq!(
        clean::urn("soundcloud:tracks:123").as_deref(),
        Some("soundcloud:tracks:123")
    );
    assert_eq!(
        clean::urn(" scd:users:scd_123456789012345 ").as_deref(),
        Some("scd:users:scd_123456789012345")
    );
    for bad in [
        "",
        "soundcloud:",
        "scd:",
        "scd:users:",
        "scd:users:12345",
        "scd:users:scd_",
        "scd:users:scd_123abc",
        "scd:tracks:scd_123",
        "spotify:users:123",
        "javascript:alert(1)",
        "soundcloud:tracks:1;drop",
    ] {
        assert_eq!(clean::urn(bad), None, "{bad}");
    }
}

#[test]
fn validate_accepts_native_user_embed_with_storage_avatar() {
    let avatar = "https://storage.scnative.dev/user-media/avatars/scd_123.webp";
    let embed = user_embed("scd:users:scd_123456789012345", Some(avatar));
    let cleaned = validate(&embed).expect("native user embed must validate");
    assert_eq!(cleaned.urn, "scd:users:scd_123456789012345");
    assert_eq!(cleaned.artwork_url.as_deref(), Some(avatar));

    let star_avatar = "https://storage-star.scnative.dev/user-media/avatars/scd_123.webp";
    let star_embed = user_embed("scd:users:scd_123456789012345", Some(star_avatar));
    let cleaned_star = validate(&star_embed).expect("storage-star avatar must validate");
    assert_eq!(cleaned_star.artwork_url.as_deref(), Some(star_avatar));
}

#[test]
fn artwork_allows_sndcdn_and_scnative_storage_hosts_only() {
    for good in [
        "https://sndcdn.com/a.jpg",
        "https://i1.sndcdn.com/artworks-1-t500x500.jpg",
        "https://storage.scnative.dev/user-media/avatars/scd_123.webp",
        "https://storage-star.scnative.dev/user-media/avatars/scd_123.webp",
    ] {
        assert_eq!(link::artwork(Some(good)).as_deref(), Some(good), "{good}");
    }
    for bad in [
        "http://storage.scnative.dev/user-media/avatars/scd_123.webp",
        "http://storage-star.scnative.dev/user-media/avatars/scd_123.webp",
        "https://evil.com/user-media/avatars/scd_123.webp",
        "https://storage.scnative.dev.evil.com/user-media/avatars/scd_123.webp",
        "https://sub.storage.scnative.dev/user-media/avatars/scd_123.webp",
        "https://user@storage.scnative.dev/user-media/avatars/scd_123.webp",
        "https://storage.scnative.dev:444/user-media/avatars/scd_123.webp",
        "https://STORAGE.SCNATIVE.DEV/user-media/avatars/scd_123.webp",
    ] {
        assert_eq!(link::artwork(Some(bad)), None, "{bad}");
        let embed = user_embed("scd:users:scd_123456789012345", Some(bad));
        assert_eq!(validate(&embed).unwrap().artwork_url, None, "{bad}");
    }
}

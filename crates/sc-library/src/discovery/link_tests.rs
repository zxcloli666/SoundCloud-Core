use super::*;

#[test]
fn parses_bare_urns_and_routes() {
    assert_eq!(
        find_soundcloud_link("  soundcloud:tracks:42 "),
        Some(SoundCloudLink::Urn {
            urn: "soundcloud:tracks:42".into()
        })
    );
    assert_eq!(
        link_route("soundcloud:tracks:42"),
        Some("/track/soundcloud%3Atracks%3A42".into())
    );
    assert_eq!(
        link_route("soundcloud:playlists:7"),
        Some("/playlist/soundcloud%3Aplaylists%3A7".into())
    );
    assert_eq!(
        link_route("soundcloud:users:9"),
        Some("/user/soundcloud%3Ausers%3A9".into())
    );
    assert_eq!(
        find_soundcloud_link(" scd:users:scd_797234056932213 "),
        Some(SoundCloudLink::Urn {
            urn: "scd:users:scd_797234056932213".into()
        })
    );
    assert_eq!(
        link_route("scd:users:scd_797234056932213"),
        Some("/user/scd%3Ausers%3Ascd_797234056932213".into())
    );
    assert_eq!(link_route("scd:users:scd_"), None);
    assert_eq!(link_route("soundcloud:comments:9"), None);
}

#[test]
fn parses_urls_and_strips_extra_params() {
    assert_eq!(
        find_soundcloud_link("http://soundcloud.com/artist/song?si=123&secret_token=s-abc#t=10"),
        Some(SoundCloudLink::Url {
            url: "https://soundcloud.com/artist/song?secret_token=s-abc".into()
        })
    );
    assert_eq!(
        find_soundcloud_link("https://on.soundcloud.com/AbCd123."),
        Some(SoundCloudLink::Url {
            url: "https://on.soundcloud.com/AbCd123".into()
        })
    );
    assert_eq!(
        find_soundcloud_link("https://api-v2.soundcloud.com/tracks/555"),
        Some(SoundCloudLink::Urn {
            urn: "soundcloud:tracks:555".into()
        })
    );
    assert_eq!(
        find_soundcloud_link(
            "https://w.soundcloud.com/player/?url=https%3A%2F%2Fapi.soundcloud.com%2Fplaylists%2F99"
        ),
        Some(SoundCloudLink::Urn {
            urn: "soundcloud:playlists:99".into()
        })
    );
}

#[test]
fn ignores_non_entity_paths_and_spoofed_hosts() {
    assert_eq!(
        find_soundcloud_link("https://soundcloud.com/discover"),
        None
    );
    assert_eq!(
        find_soundcloud_link("https://soundcloud.com/search?q=hi"),
        None
    );
    assert_eq!(
        find_soundcloud_link("https://evil.soundcloud.com.x.io/a/b"),
        None
    );
    assert_eq!(
        find_soundcloud_link("https://user@soundcloud.com/a/b"),
        None
    );
    assert_eq!(find_soundcloud_link("just a search query"), None);
}

#[test]
fn classifies_resolve_errors() {
    assert_eq!(
        failure_from_error(&ApiError::Status {
            status: 404,
            body: "nope".into(),
            retry_after: None,
        }),
        LinkFailure::NotFound
    );
    assert_eq!(
        failure_from_error(&ApiError::Status {
            status: 400,
            body: "bad".into(),
            retry_after: None,
        }),
        LinkFailure::Unsupported
    );
    assert_eq!(
        failure_from_error(&ApiError::Status {
            status: 429,
            body: "busy".into(),
            retry_after: None,
        }),
        LinkFailure::Unreachable
    );
    assert_eq!(
        failure_from_error(&ApiError::Status {
            status: 503,
            body: "down".into(),
            retry_after: None,
        }),
        LinkFailure::Unreachable
    );
}

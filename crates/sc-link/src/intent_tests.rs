use super::*;

const TOKEN: &str = "abcdefghijklmnop_-ABCDEF0123456789";

#[test]
fn the_auth_callback_keeps_its_old_rules() {
    assert_eq!(
        parse_intent("sc://auth?code=c&state=s").unwrap(),
        LinkIntent::Auth {
            code: "c".into(),
            state: "s".into()
        }
    );
    assert_eq!(
        parse_intent("scd://auth?code=c&state=s"),
        Err(Error::Target)
    );
}

#[test]
fn a_qr_address_carries_its_token_and_mode() {
    for scheme in ["scd", "sc", "SCD"] {
        let raw = format!("{scheme}://link?token={TOKEN}&mode=push");
        assert_eq!(
            parse_intent(&raw).unwrap(),
            LinkIntent::Qr {
                token: TOKEN.into(),
                mode: QrMode::Push
            }
        );
    }
    let pull = parse_intent(&format!("scd://link/?mode=pull&token={TOKEN}")).unwrap();
    assert!(matches!(
        pull,
        LinkIntent::Qr {
            mode: QrMode::Pull,
            ..
        }
    ));
}

#[test]
fn a_qr_address_with_a_bad_token_or_mode_is_refused() {
    let short = parse_intent("scd://link?token=abc&mode=pull");
    assert_eq!(short, Err(Error::Length("token")));
    let dotted = format!("scd://link?token={TOKEN}.x&mode=pull");
    assert_eq!(parse_intent(&dotted), Err(Error::Charset("token")));
    let odd = format!("scd://link?token={TOKEN}&mode=both");
    assert_eq!(parse_intent(&odd), Err(Error::Charset("mode")));
    let none = format!("scd://link?token={TOKEN}");
    assert_eq!(parse_intent(&none), Err(Error::Missing("mode")));
}

#[test]
fn a_chat_invite_needs_the_scd_scheme() {
    let raw = format!("scd://invite?token={TOKEN}");
    assert_eq!(
        parse_intent(&raw).unwrap(),
        LinkIntent::Invite {
            token: TOKEN.into()
        }
    );
    assert_eq!(
        parse_intent("scd://invite?token=K7M2QX").unwrap(),
        LinkIntent::Invite {
            token: "K7M2QX".into()
        }
    );
    assert_eq!(
        parse_intent("scd://invite?token=abc"),
        Err(Error::Length("token"))
    );
    let wrong = format!("sc://invite?token={TOKEN}");
    assert_eq!(parse_intent(&wrong), Err(Error::Target));
}

#[test]
fn partner_ref_links_normalize_slug_and_validate_bonus() {
    assert_eq!(
        parse_intent("sc://ref/vanya").unwrap(),
        LinkIntent::Ref {
            slug: "vanya".into(),
            choice: None,
        }
    );
    assert_eq!(
        parse_intent("sc://ref/VANYA/?bonus=discount").unwrap(),
        LinkIntent::Ref {
            slug: "vanya".into(),
            choice: Some("discount".into()),
        }
    );
    assert_eq!(
        parse_intent("SC://REF/van_ya-01?bonus=days#frag").unwrap(),
        LinkIntent::Ref {
            slug: "van_ya-01".into(),
            choice: Some("days".into()),
        }
    );
    assert_eq!(
        parse_intent("sc://ref/vanya?bonus=unknown").unwrap(),
        LinkIntent::Ref {
            slug: "vanya".into(),
            choice: None,
        }
    );
    assert_eq!(
        parse_intent("sc://ref/vanya?foo=1&bonus=a%20b").unwrap(),
        LinkIntent::Ref {
            slug: "vanya".into(),
            choice: None,
        }
    );
    let edge = "a".repeat(32);
    assert_eq!(
        parse_intent(&format!("sc://ref/{edge}")).unwrap(),
        LinkIntent::Ref {
            slug: edge,
            choice: None,
        }
    );
}

#[test]
fn partner_ref_links_refuse_bad_slugs_and_wrong_scheme() {
    assert_eq!(parse_intent("sc://ref"), Err(Error::Missing("slug")));
    assert_eq!(parse_intent("sc://ref/"), Err(Error::Missing("slug")));
    assert_eq!(parse_intent("sc://ref//"), Err(Error::Missing("slug")));
    assert_eq!(parse_intent("sc://ref/ab"), Err(Error::Length("slug")));
    let too_long = "a".repeat(33);
    assert_eq!(
        parse_intent(&format!("sc://ref/{too_long}")),
        Err(Error::Length("slug"))
    );
    for bad in [
        "sc://ref/va.nya",
        "sc://ref/vanya/extra",
        "sc://ref/va%20nya",
        "sc://ref/vanya!",
        "sc://ref/vanya//",
    ] {
        assert_eq!(parse_intent(bad), Err(Error::Charset("slug")), "{bad}");
    }
    assert_eq!(parse_intent("scd://ref/vanya"), Err(Error::Target));
}

#[test]
fn soundcloud_pages_become_resolve_intents() {
    for raw in [
        "https://soundcloud.com/artist/track",
        "https://www.soundcloud.com/artist",
        "https://m.soundcloud.com/artist/sets/mix?si=1",
        "https://on.soundcloud.com/AbC123",
        "HTTPS://SoundCloud.com/a/b",
    ] {
        assert!(
            matches!(parse_intent(raw), Ok(LinkIntent::Resolve { .. })),
            "{raw}"
        );
    }
    assert_eq!(
        parse_intent("http://soundcloud.com/a/b").unwrap(),
        LinkIntent::Resolve {
            url: "https://soundcloud.com/a/b".into()
        }
    );
}

#[test]
fn other_web_addresses_and_look_alikes_are_refused() {
    for raw in [
        "https://soundcloud.com",
        "https://soundcloud.com/",
        "https://evil.com/soundcloud.com/a",
        "https://soundcloud.com.evil.com/a/b",
        "https://user@soundcloud.com/a/b",
        "https://soundcloud.com:8443/a/b",
        "https://example.com/x",
    ] {
        assert_eq!(parse_intent(raw), Err(Error::Target), "{raw}");
    }
    assert_eq!(parse_intent("ftp://soundcloud.com/a"), Err(Error::Scheme));
    assert_eq!(parse_intent("just words"), Err(Error::Scheme));
}

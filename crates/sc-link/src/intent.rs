use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::parse::{Error, field, is_token_byte, strip_scheme_of};
use crate::qr::QrMode;

const WEB_HOSTS: [&str; 4] = [
    "soundcloud.com",
    "www.soundcloud.com",
    "m.soundcloud.com",
    "on.soundcloud.com",
];
const TOKEN_MIN: usize = 16;
const TOKEN_MAX: usize = 128;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LinkIntent {
    Auth { code: String, state: String },
    Qr { token: String, mode: QrMode },
    Invite { token: String },
    Resolve { url: String },
}

impl LinkIntent {
    pub(crate) fn key(&self) -> &str {
        match self {
            Self::Auth { state, .. } => state,
            Self::Qr { token, .. } | Self::Invite { token } => token,
            Self::Resolve { url } => url,
        }
    }
}

pub fn parse_intent(raw: &str) -> Result<LinkIntent, Error> {
    let raw = raw.trim();
    if let Some(url) = web(raw)? {
        return Ok(LinkIntent::Resolve { url });
    }
    let (scheme, rest) = strip_scheme_of(raw)?;
    let rest = rest.split('#').next().unwrap_or_default();
    let (target, query) = rest.split_once('?').unwrap_or((rest, ""));
    let target = target.strip_suffix('/').unwrap_or(target);
    match (scheme.as_str(), target.to_ascii_lowercase().as_str()) {
        ("sc", "auth") => Ok(LinkIntent::Auth {
            code: field(query, "code")?,
            state: field(query, "state")?,
        }),
        ("sc" | "scd", "link") => Ok(LinkIntent::Qr {
            token: token(query)?,
            mode: mode(query)?,
        }),
        ("scd", "invite") => Ok(LinkIntent::Invite {
            token: invite_token(query)?,
        }),
        ("sc" | "scd", _) => Err(Error::Target),
        _ => Err(Error::Scheme),
    }
}

fn invite_token(query: &str) -> Result<String, Error> {
    let value = field(query, "token")?;
    let valid_len = value.len() == 6 || (TOKEN_MIN..=TOKEN_MAX).contains(&value.len());
    if !valid_len {
        return Err(Error::Length("token"));
    }
    if !value
        .bytes()
        .all(|byte| is_token_byte(byte) && byte != b'.' && byte != b'~')
    {
        return Err(Error::Charset("token"));
    }
    Ok(value)
}

fn token(query: &str) -> Result<String, Error> {
    let value = field(query, "token")?;
    if !(TOKEN_MIN..=TOKEN_MAX).contains(&value.len()) {
        return Err(Error::Length("token"));
    }
    if !value
        .bytes()
        .all(|byte| is_token_byte(byte) && byte != b'.' && byte != b'~')
    {
        return Err(Error::Charset("token"));
    }
    Ok(value)
}

fn mode(query: &str) -> Result<QrMode, Error> {
    match field(query, "mode")?.as_str() {
        "pull" => Ok(QrMode::Pull),
        "push" => Ok(QrMode::Push),
        _ => Err(Error::Charset("mode")),
    }
}

fn web(raw: &str) -> Result<Option<String>, Error> {
    let Some((scheme, rest)) = raw.split_once("://") else {
        return Ok(None);
    };
    if !scheme.eq_ignore_ascii_case("https") && !scheme.eq_ignore_ascii_case("http") {
        return Ok(None);
    }
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (host, path) = rest.split_at(end);
    if !WEB_HOSTS.contains(&host.to_ascii_lowercase().as_str()) {
        return Err(Error::Target);
    }
    let path = path.split(['?', '#']).next().unwrap_or_default();
    if path.trim_matches('/').is_empty() {
        return Err(Error::Target);
    }
    Ok(Some(format!("https://{rest}")))
}

#[cfg(test)]
mod tests {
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
}

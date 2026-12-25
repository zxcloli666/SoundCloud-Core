use std::borrow::Cow;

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
const REF_SLUG_MIN: usize = 3;
const REF_SLUG_MAX: usize = 32;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LinkIntent {
    Auth {
        code: String,
        state: String,
    },
    Qr {
        token: String,
        mode: QrMode,
    },
    Invite {
        token: String,
    },
    Resolve {
        url: String,
    },
    Ref {
        slug: String,
        choice: Option<String>,
    },
}

impl LinkIntent {
    pub(crate) fn key(&self) -> Cow<'_, str> {
        match self {
            Self::Auth { state, .. } => Cow::Borrowed(state),
            Self::Qr { token, .. } | Self::Invite { token } => Cow::Borrowed(token),
            Self::Resolve { url } => Cow::Borrowed(url),
            Self::Ref { slug, choice } => Cow::Owned(format!(
                "ref:{slug}:{}",
                choice.as_deref().unwrap_or_default()
            )),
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
    if scheme == "sc"
        && let Some(parsed) = parse_ref(target, query)?
    {
        return Ok(parsed);
    }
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

fn parse_ref(target: &str, query: &str) -> Result<Option<LinkIntent>, Error> {
    if target.eq_ignore_ascii_case("ref") {
        return Err(Error::Missing("slug"));
    }
    let Some((host, slug)) = target.split_once('/') else {
        return Ok(None);
    };
    if !host.eq_ignore_ascii_case("ref") {
        return Ok(None);
    }
    Ok(Some(LinkIntent::Ref {
        slug: ref_slug(slug)?,
        choice: ref_choice(query),
    }))
}

fn ref_slug(raw: &str) -> Result<String, Error> {
    if raw.is_empty() {
        return Err(Error::Missing("slug"));
    }
    if !(REF_SLUG_MIN..=REF_SLUG_MAX).contains(&raw.len()) {
        return Err(Error::Length("slug"));
    }
    if !raw
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
    {
        return Err(Error::Charset("slug"));
    }
    Ok(raw.to_ascii_lowercase())
}

fn ref_choice(query: &str) -> Option<String> {
    let value = query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .find(|(key, _)| *key == "bonus")
        .map(|(_, value)| value)?;
    match value {
        "days" | "discount" => Some(value.to_owned()),
        _ => None,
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
#[path = "intent_tests.rs"]
mod tests;

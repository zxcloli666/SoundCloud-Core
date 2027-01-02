use std::sync::OnceLock;

use regex::Regex;

pub fn cut(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

pub fn sanitize_line(text: &str, max: usize) -> String {
    let flat: String = text
        .chars()
        .map(|ch| match ch {
            '\r' | '\n' => ' ',
            other => other,
        })
        .take(max)
        .collect();
    flat
}

fn query_secret() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)([?&](?:session_id|access_token|refresh_token|oauth_token|token|client_secret|client_id|secret|signature|policy|key-pair-id|x-amz-[a-z-]+|api_key|apikey|sk)=)[^&\s\x22'<>)\]]+",
        )
        .expect("valid query redaction regex")
    })
}

fn bare_key_secret() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)(\b(?:api_key|apikey|sk)=)[^&\s\x22'<>)\],;]+")
            .expect("valid api key redaction regex")
    })
}

fn auth_header_secret() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)\b(bearer|oauth)\s+[A-Za-z0-9._~+/=-]{8,}")
            .expect("valid auth redaction regex")
    })
}

fn session_header_secret() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)(\bx-session-id\x22?\s*[:=]\s*\x22?)[^\s\x22'<>)\],;]+")
            .expect("valid session header redaction regex")
    })
}

fn cookie_header_secret() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)(\b(?:set-)?cookie\s*:\s*)[^\r\n]+")
            .expect("valid cookie header redaction regex")
    })
}

fn scd_session_cookie() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)(\bscd_session=)[^;\s\x22'<>)\]]+")
            .expect("valid scd_session redaction regex")
    })
}

fn local_token_fragment() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)(#t=)[0-9a-fA-F._~+/=-]+").expect("valid fragment token redaction regex")
    })
}

fn vless_uri_secret() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)vless://[^\s\x22'<>)\]]+").expect("valid vless uri redaction regex")
    })
}

fn vpn_param_secret() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)(\b(?:pbk|sid)=)[^&\s\x22'<>)\],;]+")
            .expect("valid vpn param redaction regex")
    })
}

pub fn redact(message: &str) -> String {
    let out = vless_uri_secret().replace_all(message, "vless://***");
    let out = vpn_param_secret().replace_all(&out, "${1}***");
    let out = query_secret().replace_all(&out, "${1}***");
    let out = bare_key_secret().replace_all(&out, "${1}***");
    let out = auth_header_secret().replace_all(&out, "${1} ***");
    let out = session_header_secret().replace_all(&out, "${1}***");
    let out = scd_session_cookie().replace_all(&out, "${1}***");
    let out = cookie_header_secret().replace_all(&out, "${1}***");
    local_token_fragment()
        .replace_all(&out, "${1}***")
        .into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_session_and_signed_url_params() {
        let line = redact(
            "GET /stream/soundcloud:tracks:1?hq&session_id=abc123&format=mp3 then https://s3.example/x.mp3?X-Amz-Signature=deadbeef&X-Amz-Credential=key%2Fdate",
        );
        assert_eq!(
            line,
            "GET /stream/soundcloud:tracks:1?hq&session_id=***&format=mp3 then https://s3.example/x.mp3?X-Amz-Signature=***&X-Amz-Credential=***"
        );
    }

    #[test]
    fn redacts_authorization_tokens() {
        assert_eq!(
            redact("Authorization: OAuth 2-123456-abcdefgh failed"),
            "Authorization: OAuth *** failed"
        );
        assert_eq!(redact("Bearer eyJhbGciOi.payload"), "Bearer ***");
    }

    #[test]
    fn keeps_plain_messages() {
        let line = "[TrackCache] downloaded soundcloud:tracks:1 via api - 120 KB in 40ms";
        assert_eq!(redact(line), line);
    }

    #[test]
    fn redacts_headers_cookies_local_tokens_and_api_keys() {
        assert_eq!(
            redact("x-session-id: tok_secret_12345"),
            "x-session-id: ***"
        );
        assert_eq!(
            redact(r#"{"x-session-id": "tok_secret_12345"}"#),
            r#"{"x-session-id": "***"}"#
        );
        let cookie = redact("Cookie: scd_session=deadbeef0123; other=abc");
        assert!(!cookie.contains("deadbeef0123"));
        assert!(cookie.starts_with("Cookie: "));
        assert_eq!(redact("scd_session=deadbeef0123"), "scd_session=***");
        assert_eq!(
            redact("open http://127.0.0.1:4567/#t=0123456789abcdef"),
            "open http://127.0.0.1:4567/#t=***"
        );
        assert_eq!(
            redact("https://ws.audioscrobbler.com/2.0/?method=a&api_key=k123&sk=s456&apikey=k789"),
            "https://ws.audioscrobbler.com/2.0/?method=a&api_key=***&sk=***&apikey=***"
        );
        assert_eq!(
            redact("call api_key=abc apikey=def sk=ghi"),
            "call api_key=*** apikey=*** sk=***"
        );
    }

    #[test]
    fn redacts_vless_uris_and_reality_params() {
        let uri = "dial vless://550e8400-e29b-41d4-a716-446655440000@1.2.3.4:443?security=reality&pbk=secretPubKey123&sid=deadbeef#eu";
        let out = redact(uri);
        assert_eq!(out, "dial vless://***");
        assert!(!out.contains("550e8400"));
        assert!(!out.contains("1.2.3.4"));
        assert!(!out.contains("secretPubKey123"));
        assert!(!out.contains("deadbeef"));

        let params = redact("config pbk=AbCdEf123456&sid=0123456789abcdef done");
        assert_eq!(params, "config pbk=***&sid=*** done");
    }

    #[test]
    fn cuts_by_unicode_characters() {
        assert_eq!(cut("abcdef", 3), "abc");
        assert_eq!(cut("ab", 3), "ab");
        assert_eq!(cut("ыыыы", 2), "ыы");
        assert_eq!(sanitize_line("a\nb\rc", 10), "a b c");
    }
}

use sc_i18n::{Lang, text, text_with};
use sc_settings::Language;

use crate::types::{RoomError, RoomNotice, RoomNoticeKind};

pub fn lang_of(language: Language) -> Lang {
    match language {
        Language::En => Lang::En,
        Language::Ru => Lang::Ru,
        Language::Tr => Lang::Tr,
        Language::Ko => Lang::Ko,
        Language::Pt => Lang::Pt,
        Language::Es => Lang::Es,
        Language::Fr => Lang::Fr,
        Language::Uk => Lang::Uk,
        Language::De => Lang::De,
        Language::Ar => Lang::Ar,
        Language::Zh => Lang::Zh,
    }
}

pub fn error_key(error: RoomError) -> &'static str {
    match error {
        RoomError::NotFound => "rooms.errors_not_found",
        RoomError::Closed => "rooms.errors_closed",
        RoomError::Full => "rooms.errors_full",
        RoomError::SignIn => "rooms.errors_sign_in",
        RoomError::Banned => "rooms.room_errors_banned",
        RoomError::InvalidCode => "rooms.errors_invalid_code",
        RoomError::Muted => "rooms.room_errors_muted",
        RoomError::SlowMode => "rooms.room_errors_slow_mode",
        RoomError::Unavailable => "rooms.room_errors_unavailable",
        RoomError::NotMember => "rooms.room_errors_not_member",
        RoomError::Busy => "rooms.room_errors_busy",
        RoomError::Offline => "rooms.room_errors_offline",
        RoomError::Disabled => "rooms.room_errors_disabled",
        RoomError::Invalid => "rooms.room_errors_invalid",
        RoomError::StarRequired
        | RoomError::MediaStarRequired
        | RoomError::BackdropStarRequired => "rooms.room_errors_room_star_required",
        RoomError::RequestLimit | RoomError::BackdropCooldown => "rooms.room_errors_request_limit",
        RoomError::MediaUploadsPaused | RoomError::QuotaExceeded | RoomError::NotReady => {
            "rooms.room_errors_unavailable"
        }
        RoomError::MediaMissing => "rooms.room_errors_not_found",
        RoomError::Generic => "rooms.errors_generic",
    }
}

pub fn error_text(lang: Lang, error: RoomError) -> String {
    text(lang, error_key(error))
}

pub fn share_text(lang: Lang, code: &str) -> String {
    text_with(lang, "rooms.share_text", &[("code", code)])
}

pub fn notice(lang: Lang, kind: RoomNoticeKind) -> RoomNotice {
    let (message, detail) = match &kind {
        RoomNoticeKind::MemberJoined { name } => (
            text_with(lang, "rooms.toast_joined", &[("name", name)]),
            None,
        ),
        RoomNoticeKind::MemberLeft { name } => {
            (text_with(lang, "rooms.toast_left", &[("name", name)]), None)
        }
        RoomNoticeKind::HostLeads { host } => (
            text_with(lang, "rooms.toast_host_leads", &[("name", host)]),
            Some(text(lang, "rooms.toast_host_leads_hint")),
        ),
        RoomNoticeKind::YouLead => (text(lang, "rooms.room_toast_you_lead"), None),
        RoomNoticeKind::RoomEnded { had_chat } => (
            text(
                lang,
                if *had_chat {
                    "rooms.room_toast_ended"
                } else {
                    "rooms.toast_ended"
                },
            ),
            None,
        ),
        RoomNoticeKind::Kicked => (text(lang, "rooms.room_toast_kicked"), None),
        RoomNoticeKind::Evicted => (text(lang, "rooms.toast_evicted"), None),
        RoomNoticeKind::Error { error } => (error_text(lang, *error), None),
    };
    RoomNotice {
        kind,
        text: message,
        detail,
    }
}

pub fn redact_code(code: &str) -> String {
    let head: String = code.chars().take(2).collect();
    if head.is_empty() {
        "***".to_owned()
    } else {
        format!("{head}****")
    }
}

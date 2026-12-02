use crate::rules::{NEW_MEMBER_MS, TITLE_MAX, can_moderate};
use crate::types::{RoomExit, RoomLinkBlock};
use crate::wire::WireRoomView;

pub fn clean_title(raw: &str) -> String {
    let mapped: String = raw
        .chars()
        .map(|ch| if is_blank(ch) { ' ' } else { ch })
        .filter(|ch| is_visible(*ch))
        .collect();
    let collapsed = mapped
        .split(' ')
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let cut: String = collapsed.chars().take(TITLE_MAX).collect();
    cut.trim_end().to_owned()
}

fn is_visible(ch: char) -> bool {
    let code = ch as u32;
    !matches!(
        code,
        0x00..=0x1f | 0x7f..=0x9f | 0x200b..=0x200f | 0x202a..=0x202e | 0x2060..=0x2069 | 0xfeff
    )
}

fn is_blank(ch: char) -> bool {
    ch == '\u{0085}' || (ch != '\u{feff}' && ch.is_whitespace())
}

pub fn room_title(view: &WireRoomView) -> Option<String> {
    let title = view.title.as_deref()?.trim();
    (!title.is_empty()).then(|| title.to_owned())
}

pub fn has_link(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    for prefix in ["https://", "http://", "scd://"] {
        let mut from = 0;
        while let Some(pos) = lower[from..].find(prefix) {
            let after = from + pos + prefix.len();
            if after < bytes.len()
                && !lower[after..]
                    .chars()
                    .next()
                    .is_some_and(char::is_whitespace)
            {
                return true;
            }
            from = after;
        }
    }
    let mut from = 0;
    while let Some(pos) = lower[from..].find("www.") {
        let at = from + pos;
        let after = at + 4;
        let boundary = lower[..at]
            .chars()
            .next_back()
            .is_none_or(|prev| !(prev.is_ascii_alphanumeric() || matches!(prev, '_' | '.' | '@')));
        let has_tail = after < bytes.len()
            && !lower[after..]
                .chars()
                .next()
                .is_some_and(char::is_whitespace);
        if boundary && has_tail {
            return true;
        }
        from = after;
    }
    false
}

pub fn links_off(view: &WireRoomView, user_id: Option<&str>) -> bool {
    !view.links && !can_moderate(view, user_id)
}

pub fn links_open_at(view: &WireRoomView, user_id: Option<&str>) -> i64 {
    if !view.public || can_moderate(view, user_id) {
        return 0;
    }
    let Some(user_id) = user_id else {
        return 0;
    };
    view.members
        .iter()
        .find(|member| member.user_id == user_id)
        .map_or(0, |member| member.joined_at + NEW_MEMBER_MS)
}

pub fn link_block(view: &WireRoomView, user_id: Option<&str>, now: i64) -> Option<RoomLinkBlock> {
    if links_off(view, user_id) {
        return Some(RoomLinkBlock::Off);
    }
    if now < links_open_at(view, user_id) {
        return Some(RoomLinkBlock::New);
    }
    None
}

pub fn exit_of(status: u16, code: Option<&str>, was_live: bool) -> Option<RoomExit> {
    if status != 404 {
        return None;
    }
    if code == Some("room_not_member") {
        Some(if was_live {
            RoomExit::Kicked
        } else {
            RoomExit::Evicted
        })
    } else {
        Some(RoomExit::Ended)
    }
}

pub fn exit_toast_key(exit: RoomExit, with_chat: bool, was_guest: bool) -> Option<&'static str> {
    match exit {
        RoomExit::Kicked => Some("rooms.room_toast_kicked"),
        RoomExit::Evicted => Some("rooms.toast_evicted"),
        RoomExit::Ended if with_chat => Some("rooms.room_toast_ended"),
        RoomExit::Ended if was_guest => Some("rooms.toast_ended"),
        RoomExit::Ended => None,
    }
}

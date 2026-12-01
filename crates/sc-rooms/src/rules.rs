use sc_chat::{RoomImages, SystemEvent, SystemKind};

pub use crate::changes::{
    RoomChange, RoomRowKind, can_forward_from, chat_error_kind, chat_members, open_room_error,
    room_changes, room_row_kind, session_error, strip_track, track_embed,
};
pub use crate::links::{
    clean_title, exit_of, exit_toast_key, has_link, link_block, links_off, links_open_at,
    room_title,
};
use crate::types::{FREE_MODS_MAX, RoomMemberActions, RoomModAction, RoomSeatsState};
use crate::wire::{WireMember, WireRoomView};

pub const CODE_LENGTH: usize = 6;
pub const TITLE_MAX: usize = 48;
pub const NEW_MEMBER_MS: i64 = 60_000;
pub const MUTE_MINUTES: [u32; 3] = [5, 15, 60];
pub const SLOW_MODE_SECONDS: [u32; 5] = [0, 3, 10, 30, 60];

const CODE_ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

pub fn clean_code(input: &str) -> String {
    input
        .chars()
        .map(|ch| ch.to_ascii_uppercase())
        .filter(|ch| ch.is_ascii() && CODE_ALPHABET.contains(&(*ch as u8)))
        .take(CODE_LENGTH)
        .collect()
}

pub fn normalize_code(input: &str) -> Option<String> {
    let code: String = input
        .chars()
        .filter(|ch| !ch.is_whitespace() && *ch != '-')
        .map(|ch| ch.to_ascii_uppercase())
        .collect();
    let valid = code.len() == CODE_LENGTH && code.bytes().all(|byte| CODE_ALPHABET.contains(&byte));
    valid.then_some(code)
}

pub fn is_host(view: &WireRoomView, user_id: Option<&str>) -> bool {
    user_id.is_some_and(|id| !id.is_empty() && view.host_id == id)
}

pub fn is_moderator(view: &WireRoomView, user_id: Option<&str>) -> bool {
    user_id.is_some_and(|id| !id.is_empty() && view.moderators.iter().any(|m| m == id))
}

pub fn can_moderate(view: &WireRoomView, user_id: Option<&str>) -> bool {
    is_host(view, user_id) || is_moderator(view, user_id)
}

pub fn moderator_pick(view: &WireRoomView, event: &SystemEvent) -> bool {
    event.kind == SystemKind::Suggest && is_moderator(view, event.actor.as_deref())
}

pub fn muted_until(view: &WireRoomView, user_id: Option<&str>, now: i64) -> Option<i64> {
    let user_id = user_id?;
    view.muted
        .iter()
        .find(|entry| entry.user_id == user_id && entry.until_ms > now)
        .map(|entry| entry.until_ms)
}

pub fn moderators_max(view: &WireRoomView) -> usize {
    if view.perks.mods_max > 0 {
        view.perks.mods_max
    } else {
        FREE_MODS_MAX
    }
}

pub fn member_actions(
    view: &WireRoomView,
    actor: Option<&str>,
    target: &str,
) -> Option<RoomMemberActions> {
    let actor = actor?;
    if actor.is_empty() || actor == target {
        return None;
    }
    if !can_moderate(view, Some(actor)) || is_host(view, Some(target)) {
        return None;
    }
    if !view.members.iter().any(|member| member.user_id == target) {
        return None;
    }
    let host = is_host(view, Some(actor));
    let target_mod = is_moderator(view, Some(target));
    if !host && target_mod {
        return None;
    }
    Some(RoomMemberActions {
        kick: true,
        mute: true,
        ban: host,
        moderator: host.then_some(if target_mod {
            RoomModAction::Remove
        } else {
            RoomModAction::Add
        }),
        moderators_full: !target_mod && view.moderators.len() >= moderators_max(view),
    })
}

fn member_rank(view: &WireRoomView, member: &WireMember) -> u8 {
    if member.user_id == view.host_id {
        0
    } else if is_moderator(view, Some(&member.user_id)) {
        1
    } else if view.online.iter().any(|id| id == &member.user_id) {
        2
    } else {
        3
    }
}

pub fn ordered_members(view: &WireRoomView) -> Vec<WireMember> {
    let mut members = view.members.clone();
    members.sort_by(|a, b| {
        member_rank(view, a)
            .cmp(&member_rank(view, b))
            .then_with(|| a.joined_at.cmp(&b.joined_at))
    });
    members
}

pub fn online_guests(view: &WireRoomView) -> Vec<&WireMember> {
    view.members
        .iter()
        .filter(|member| {
            member.user_id != view.host_id && view.online.iter().any(|id| id == &member.user_id)
        })
        .collect()
}

pub fn next_host<'a>(view: &'a WireRoomView, leaving: &str) -> Option<&'a WireMember> {
    let mut next: Option<&WireMember> = None;
    for member in &view.members {
        if member.user_id == leaving || !view.online.iter().any(|id| id == &member.user_id) {
            continue;
        }
        let earlier = match next {
            None => true,
            Some(best) => {
                member.joined_at < best.joined_at
                    || (member.joined_at == best.joined_at && member.user_id < best.user_id)
            }
        };
        if earlier {
            next = Some(member);
        }
    }
    next
}

pub fn member_name<'a>(view: &'a WireRoomView, user_id: Option<&str>) -> Option<&'a str> {
    let user_id = user_id?;
    view.members
        .iter()
        .find(|member| member.user_id == user_id)
        .map(|member| member.name.as_str())
}

pub fn seats_state(members: usize, capacity: usize) -> RoomSeatsState {
    if members > capacity {
        RoomSeatsState::Over
    } else if members >= capacity {
        RoomSeatsState::Full
    } else {
        RoomSeatsState::Open
    }
}

pub fn resolve_images_policy(stored: Option<RoomImages>, public: bool) -> RoomImages {
    match (stored, public) {
        (None | Some(RoomImages::Members), true) => RoomImages::Mods,
        (None, false) => RoomImages::Members,
        (Some(policy), _) => policy,
    }
}

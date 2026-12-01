use crate::rules::{
    is_host, is_moderator, link_block, member_actions, muted_until, next_host, ordered_members,
    resolve_images_policy, room_title, seats_state,
};
use crate::state::SessionData;
use crate::types::{
    OpenRoomItem, OpenRoomTrack, RoomMemberRole, RoomMemberView, RoomPhase, RoomPlaybackStatus,
    RoomPlaybackView, RoomRole, RoomState, RoomSync, RoomSyncBadge, RoomSyncBadgeKind,
    RoomSyncStats, RoomSyncStatus, RoomSyncTone,
};
use crate::wire::{WireOpenRoom, WirePlayback};

pub(crate) fn compute_badge(data: &SessionData) -> Option<RoomSyncBadge> {
    let room = data.room.as_ref()?;
    if data.phase == RoomPhase::Reconnecting {
        return Some(RoomSyncBadge {
            tone: RoomSyncTone::Warn,
            kind: RoomSyncBadgeKind::Reconnecting,
            count: 0,
        });
    }
    if data.role == Some(RoomRole::Host) {
        if data.waiting_for > 0 {
            return Some(RoomSyncBadge {
                tone: RoomSyncTone::Busy,
                kind: RoomSyncBadgeKind::Waiting,
                count: data.waiting_for,
            });
        }
        let listeners = room
            .online
            .iter()
            .filter(|id| id.as_str() != room.host_id.as_str())
            .count();
        return Some(if listeners > 0 {
            RoomSyncBadge {
                tone: RoomSyncTone::Good,
                kind: RoomSyncBadgeKind::Hosting,
                count: listeners,
            }
        } else {
            RoomSyncBadge {
                tone: RoomSyncTone::Busy,
                kind: RoomSyncBadgeKind::Alone,
                count: 0,
            }
        });
    }
    if !room.online.iter().any(|id| id == &room.host_id) {
        return Some(RoomSyncBadge {
            tone: RoomSyncTone::Warn,
            kind: RoomSyncBadgeKind::HostAway,
            count: 0,
        });
    }
    if room.playback.status == RoomPlaybackStatus::Loading
        || data.sync_status != RoomSyncStatus::Synced
    {
        return Some(RoomSyncBadge {
            tone: RoomSyncTone::Busy,
            kind: RoomSyncBadgeKind::CatchingUp,
            count: 0,
        });
    }
    Some(RoomSyncBadge {
        tone: RoomSyncTone::Good,
        kind: RoomSyncBadgeKind::Synced,
        count: 0,
    })
}

pub(crate) fn build_sync(data: &SessionData) -> RoomSync {
    let (host_online, online_count) = match &data.room {
        Some(room) => {
            let host_online = room.online.iter().any(|id| id == &room.host_id);
            let online_count = room
                .members
                .iter()
                .filter(|member| room.online.iter().any(|id| id == &member.user_id))
                .count();
            (host_online, online_count)
        }
        None => (false, 0),
    };
    RoomSync {
        phase: data.phase,
        status: data.sync_status,
        waiting_for: data.waiting_for,
        badge: compute_badge(data),
        host_online,
        online_count,
    }
}

pub(crate) fn build_sync_stats(data: &SessionData) -> RoomSyncStats {
    RoomSyncStats {
        clock_offset_ms: data.clock.best_offset().round() as i64,
        one_way_ms: data.clock.one_way_delay().round().max(0.0) as u64,
        drift_ms: data.drift_ms,
        nudging: data.nudging,
    }
}

pub(crate) fn build_state(data: &SessionData, now: i64) -> RoomState {
    let Some(room) = &data.room else {
        return RoomState {
            phase: data.phase,
            error: data.error,
            ..RoomState::default()
        };
    };
    let self_id = data.self_id.as_deref();
    let host = is_host(room, self_id);
    let track_urn = room.playback.track_urn.as_deref();
    let members: Vec<RoomMemberView> = ordered_members(room)
        .into_iter()
        .map(|member| {
            let role = if member.user_id == room.host_id {
                RoomMemberRole::Host
            } else if is_moderator(room, Some(&member.user_id)) {
                RoomMemberRole::Moderator
            } else {
                RoomMemberRole::Member
            };
            let ready = track_urn.is_some() && member.ready_urn.as_deref() == track_urn;
            let online = room.online.iter().any(|id| id == &member.user_id);
            let muted = muted_until(room, Some(&member.user_id), now);
            let actions = member_actions(room, self_id, &member.user_id);
            RoomMemberView {
                user_id: member.user_id,
                name: member.name,
                avatar_url: member.avatar_url,
                joined_at: member.joined_at,
                ready_urn: member.ready_urn,
                ready,
                online,
                role,
                muted_until: muted,
                actions,
            }
        })
        .collect();
    let online_count = members.iter().filter(|m| m.online).count();
    let heir = self_id.and_then(|id| next_host(room, id));
    let ends_on_leave = host && heir.is_none();
    let next_host_name = heir.map(|member| member.name.clone());
    let suggestions = data
        .suggestions
        .iter()
        .cloned()
        .map(|mut item| {
            item.playing = track_urn == Some(item.urn.as_str());
            item
        })
        .collect();
    RoomState {
        phase: data.phase,
        role: data.role,
        code: Some(room.code.clone()),
        self_id: data.self_id.clone(),
        host_id: Some(room.host_id.clone()),
        public: room.public,
        title: room_title(room),
        created_at: Some(room.created_at),
        members,
        online_count,
        moderators: room.moderators.clone(),
        banned: room.banned.clone(),
        chat_enabled: room.chat_enabled,
        links: room.links,
        slow_mode_s: room.slow_mode_s,
        perks: room.perks,
        seats_state: seats_state(room.members.len(), room.perks.capacity),
        room_images: resolve_images_policy(room.room_images, room.public),
        cover: room.cover.clone(),
        backdrop: room.backdrop.clone(),
        backdrop_cooldown_until: room.backdrop_cooldown_until,
        playback: Some(playback_view(&room.playback)),
        ends_on_leave,
        next_host_name,
        muted_until: muted_until(room, self_id, now),
        link_block: link_block(room, self_id, now),
        suggestions,
        error: data.error,
    }
}

fn playback_view(pb: &WirePlayback) -> RoomPlaybackView {
    RoomPlaybackView {
        status: pb.status,
        track: pb.track.clone(),
        track_urn: pb.track_urn.clone(),
        next_track: pb.next_track.clone(),
        position_ms: pb.position_ms,
        at: pb.at,
        rate: pb.rate,
        crossfade_sec: pb.crossfade_sec,
    }
}

pub(crate) fn open_room_item(room: WireOpenRoom) -> OpenRoomItem {
    OpenRoomItem {
        host_id: room.host_id,
        title: room.title,
        host_name: room.host_name,
        host_avatar_url: room.host_avatar_url,
        status: room.status,
        track: room.track.map(|track| OpenRoomTrack {
            title: track.title,
            artist: track.artist,
            artwork_url: track.artwork_url,
        }),
        listeners: room.listeners,
        capacity: room.capacity,
        full: room.full,
        star_host: room.star_host,
        cover: room.cover,
        backdrop: room.backdrop,
        created_at: room.created_at,
    }
}

use sc_chat::{ConvId, ConversationKind, MemberState, TEXT_MAX, envelope::post_body_len};

use super::rich::compose_rich;
use super::{ChatCompose, Compose, ComposeMode, Gates, SendHint};
use crate::chat::{Chat, State};

const COUNTER_SHOW_PCT: u32 = 85;

impl Chat {
    pub(crate) fn compose_view(&self, state: &State, conv: ConvId) -> Option<ChatCompose> {
        let now = self.0.clock.now_ms();
        let (paused, blocked, text_max) = {
            let status = self.0.status.borrow();
            let text_max = status
                .config
                .as_ref()
                .map_or(TEXT_MAX as u32, |c| c.limits.text_max);
            (status.chat.send_paused, status.blocked.clone(), text_max)
        };
        let thread = state.threads.get(&conv)?;
        let public = state.public_room.as_ref().filter(|room| room.id == conv);
        let room_muted_until = state
            .room_gates
            .get(&conv)
            .and_then(|gate| gate.muted_until);
        let (attach_gate, attach_max, attach_left, attach_full, room_host) =
            self.compose_attach_state(state, conv);
        Some(thread.compose.view(&Gates {
            summary: thread.summary.as_ref(),
            paused,
            blocked: &blocked,
            public,
            room_muted_until,
            text_max,
            now,
            attach_gate,
            attach_max,
            attach_left,
            attach_full,
            room_host,
        }))
    }

    pub(crate) fn publish_compose(&self, conv: ConvId) {
        if !self.drawing() {
            return;
        }
        let state = self.state();
        let Some(view) = self.compose_view(&state, conv) else {
            return;
        };
        let family = &self.0.slices.compose;
        let key = conv.to_string();
        if family
            .read(&key, |current| *current != view)
            .unwrap_or(true)
        {
            family.set(&key, view);
        }
    }
}

impl Compose {
    pub(crate) fn view(&self, gates: &Gates<'_>) -> ChatCompose {
        let rich = compose_rich(&self.text, &self.picks);
        let rich_len = rich.text.encode_utf16().count() as u32;
        let text_max = match gates.text_max {
            0 => TEXT_MAX as u32,
            n => n,
        };
        let newcomer = (self.mode != ComposeMode::Edit)
            .then(|| gates.public.and_then(|room| room.newcomer(gates.now)))
            .flatten();
        let newcomer_bytes = newcomer.as_ref().map(|_| post_body_len(&rich.text) as u32);
        let newcomer_max = newcomer.as_ref().map(|n| n.body_max);
        let newcomer_over = newcomer_bytes
            .zip(newcomer_max)
            .is_some_and(|(used, max)| used > max);
        let show_counter = text_max > 0 && rich_len >= (text_max * COUNTER_SHOW_PCT) / 100;
        let over_max = rich_len > text_max;
        let hint = self.hint(gates, &rich.text, rich_len, text_max);
        let sending = (self.item.is_some() && !self.failed) || self.preparing > 0;
        let has_content = !self.text.trim().is_empty()
            || (self.mode != ComposeMode::Edit
                && (!self.attached.is_empty() || !self.attached_embeds.is_empty()));
        ChatCompose {
            mode: self.mode,
            target: self.target,
            text: self.text.clone(),
            caret: self.caret,
            rev: self.rev,
            can_send: has_content && hint.is_none() && !sending,
            hint,
            sending,
            mention: self.mention.clone(),
            links: self.links.clone(),
            attached_embeds: self.attached_embeds.clone(),
            album: self.album,
            attachments: self.attached.clone(),
            skipped: self.skipped.clone(),
            preparing: self.preparing,
            attach_gate: gates.attach_gate,
            attach_max: gates.attach_max,
            attach_left: gates.attach_left,
            attach_full: gates.attach_full,
            room_host: gates.room_host,
            rich_len,
            text_max,
            show_counter,
            over_max,
            newcomer_bytes,
            newcomer_max,
            newcomer_over,
        }
    }

    fn hint(
        &self,
        gates: &Gates<'_>,
        rich_text: &str,
        rich_len: u32,
        text_max: u32,
    ) -> Option<SendHint> {
        if self.failed {
            return Some(SendHint::Failed);
        }
        if gates.paused {
            return Some(SendHint::Paused);
        }
        if let Some(summary) = gates.summary {
            if summary.state == MemberState::Invited {
                return Some(SendHint::Request);
            }
            if summary.state == MemberState::Banned {
                return Some(SendHint::Banned);
            }
            if summary.state != MemberState::Active {
                return Some(SendHint::NotMember);
            }
            if summary.kind == ConversationKind::Direct
                && summary
                    .peer
                    .as_ref()
                    .is_some_and(|peer| gates.blocked.contains(&peer.id))
            {
                return Some(SendHint::Blocked);
            }
        }
        if gates
            .room_muted_until
            .is_some_and(|until| until > gates.now)
        {
            return Some(SendHint::Muted);
        }
        if rich_len > text_max {
            return Some(SendHint::TooLong);
        }
        let public = gates.public?;
        if public.muted_until.is_some_and(|until| until > gates.now) {
            return Some(SendHint::Muted);
        }
        if self.mode != ComposeMode::Edit && public.next_send_at.is_some_and(|at| at > gates.now) {
            return Some(SendHint::SlowMode);
        }
        if self.mode != ComposeMode::Edit
            && public
                .newcomer(gates.now)
                .is_some_and(|n| !n.fits(rich_text))
        {
            return Some(SendHint::Newcomer);
        }
        None
    }
}

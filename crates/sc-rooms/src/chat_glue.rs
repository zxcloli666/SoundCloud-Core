use std::time::Duration;

use sc_chat::{ChatError, ChatPhase, CoreEvent};
use sc_chat_app::{ChatState, STATUS_KEY as CHAT_STATUS_KEY};
use serde::Deserialize;
use tokio::sync::broadcast::error::RecvError;
use tokio::time::sleep;

use crate::chat_state::{self, RoomChatStep, RoomChatWish};
use crate::rules::{has_link, link_block};
use crate::state::{Rooms, stop_task};
use crate::types::{RoomChatState, RoomLinkBlock, RoomPhase};

impl Rooms {
    pub(crate) fn start_chat_watcher(&self) {
        let Some(chat) = self.0.chat.clone() else {
            return;
        };
        let initial_ready = self.chat_ready();
        self.data().last_chat_ready = initial_ready;
        let weak = self.downgrade();
        let mut events = chat.subscribe_core();
        let task = self.0.runtime.spawn(async move {
            loop {
                match events.recv().await {
                    Ok(CoreEvent::Gone(gone)) => {
                        let Some(rooms) = weak.upgrade() else {
                            return;
                        };
                        rooms.on_chat_gone(&gone.conversations);
                    }
                    Ok(CoreEvent::Messages(batch)) => {
                        let Some(rooms) = weak.upgrade() else {
                            return;
                        };
                        rooms.on_chat_messages(&batch);
                    }
                    Ok(_) | Err(RecvError::Lagged(_)) => {}
                    Err(RecvError::Closed) => return,
                }
            }
        });
        self.data().watcher_tasks.push(task.abort_handle());
    }

    pub(crate) fn on_chat_status_changed(&self) {
        let ready = self.chat_ready();
        {
            let mut data = self.data();
            if data.last_chat_ready == ready {
                return;
            }
            data.last_chat_ready = ready;
            if ready {
                data.chat_failures = 0;
                stop_task(&mut data.chat_retry_task);
                data.chat = chat_state::retry(&data.chat);
            }
        }
        self.sync_chat();
    }

    pub fn retry_chat(&self) {
        {
            let mut data = self.data();
            data.chat_failures = 0;
            stop_task(&mut data.chat_retry_task);
            data.chat = chat_state::retry(&data.chat);
        }
        self.publish_chat();
        self.sync_chat();
    }

    pub fn dismiss_chat(&self) {
        {
            let mut data = self.data();
            stop_task(&mut data.chat_retry_task);
            stop_task(&mut data.handoff_task);
            data.chat = RoomChatState::default();
        }
        self.publish_chat();
    }

    pub fn check_link(&self, text: &str) -> Option<RoomLinkBlock> {
        if !has_link(text) {
            return None;
        }
        let data = self.data();
        let room = data.room.as_ref()?;
        let now = data.clock.server_time(self.0.clock.now_ms()).round() as i64;
        link_block(room, data.self_id.as_deref(), now)
    }

    fn chat_ready(&self) -> bool {
        if self.0.chat.is_none() {
            return false;
        }
        self.0
            .app_store
            .get(CHAT_STATUS_KEY)
            .and_then(|slice| ChatState::deserialize(&*slice.value).ok())
            .is_some_and(|status| status.shown && status.phase == ChatPhase::Ready)
    }

    fn chat_wish(&self) -> Option<RoomChatWish> {
        let data = self.data();
        let room = data.room.as_ref()?;
        if matches!(data.phase, RoomPhase::Idle | RoomPhase::Connecting) || !room.chat_enabled {
            return None;
        }
        drop(data);
        if !self.chat_ready() {
            return None;
        }
        let data = self.data();
        let room = data.room.as_ref()?;
        Some(RoomChatWish {
            code: room.code.clone(),
            chat_id: room.chat_id,
        })
    }

    pub(crate) fn sync_chat(&self) {
        let wish = self.chat_wish();
        let step = {
            let mut data = self.data();
            let step = chat_state::next_step(&data.chat, wish.as_ref());
            match &step {
                RoomChatStep::Open { code } => {
                    if data.chat.code.as_deref() != Some(code.as_str()) {
                        data.chat_failures = 0;
                    }
                    stop_task(&mut data.chat_retry_task);
                    data.chat = chat_state::opening(code.clone());
                }
                RoomChatStep::Move { code } => {
                    data.chat = chat_state::moved(&data.chat, code.clone());
                }
                RoomChatStep::Clear => {
                    stop_task(&mut data.chat_retry_task);
                    data.chat = RoomChatState::default();
                }
                RoomChatStep::None => {}
            }
            step
        };
        self.publish_chat();
        if let RoomChatStep::Open { code } = step {
            let weak = self.downgrade();
            self.0.runtime.spawn(async move {
                if let Some(rooms) = weak.upgrade() {
                    rooms.open_room_chat(code).await;
                }
            });
        }
    }

    async fn open_room_chat(&self, code: String) {
        let Some(chat) = self.0.chat.clone() else {
            return;
        };
        match chat.runtime().room_chat(&code).await {
            Ok(summary) => {
                chat.refresh_rooms();
                let mut data = self.data();
                data.chat_failures = 0;
                data.chat = chat_state::opened(&data.chat, &code, summary.id);
                drop(data);
                self.publish_chat();
            }
            Err(error) => {
                let (off, err_code, retry_ms) = chat_retry_info(&error);
                let delay = {
                    let mut data = self.data();
                    if data.chat.code.as_deref() != Some(code.as_str()) || data.chat.exit.is_some()
                    {
                        return;
                    }
                    data.chat = chat_state::refused(&data.chat, &code, off);
                    if off {
                        None
                    } else {
                        let failures = data.chat_failures;
                        data.chat_failures = data.chat_failures.saturating_add(1);
                        Some(chat_state::retry_delay(err_code, retry_ms, failures))
                    }
                };
                self.publish_chat();
                if let Some(delay_ms) = delay {
                    let weak = self.downgrade();
                    let task = self.0.runtime.spawn(async move {
                        sleep(Duration::from_millis(delay_ms)).await;
                        let Some(rooms) = weak.upgrade() else {
                            return;
                        };
                        {
                            let mut data = rooms.data();
                            data.chat = chat_state::retry(&data.chat);
                        }
                        rooms.sync_chat();
                    });
                    let mut data = self.data();
                    stop_task(&mut data.chat_retry_task);
                    data.chat_retry_task = Some(task.abort_handle());
                }
            }
        }
    }

    pub(crate) fn on_chat_gone(&self, conversations: &[sc_chat::ConvId]) {
        let changed = {
            let mut data = self.data();
            let next = chat_state::gone(&data.chat, conversations);
            let diff = next != data.chat;
            data.chat = next;
            diff
        };
        if changed {
            self.publish_chat();
        }
    }
}

fn chat_retry_info(error: &ChatError) -> (bool, Option<&'static str>, Option<u64>) {
    let off = matches!(error, ChatError::Unavailable);
    let code = match error {
        ChatError::NotMember => Some("not_member"),
        ChatError::Busy { .. } => Some("busy"),
        ChatError::SlowMode { .. } => Some("slow_mode"),
        ChatError::Unavailable => Some("unavailable"),
        _ => None,
    };
    (off, code, error.retry_ms())
}

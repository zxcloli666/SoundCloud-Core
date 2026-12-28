use tokio::time::{MissedTickBehavior, interval};

use crate::rules::{clean_title, normalize_code, open_room_error, session_error};
use crate::state::{Rooms, stop_task};
use crate::text::{redact_code, share_text};
use crate::types::{RoomChatState, RoomError, RoomOpenList, RoomState};
use crate::view::open_room_item;
use crate::wire::WireProfile;

impl Rooms {
    pub fn state(&self) -> RoomState {
        self.0.slices.state.get()
    }

    pub fn open_rooms_state(&self) -> RoomOpenList {
        self.0.slices.open.get()
    }

    pub fn chat_state(&self) -> RoomChatState {
        self.0.slices.chat.get()
    }

    pub fn clear_error(&self) {
        self.data().error = None;
        self.publish_all();
    }

    pub fn current_share_text(&self) -> Option<String> {
        let code = self.data().room.as_ref().map(|room| room.code.clone())?;
        Some(share_text(self.lang(), &code))
    }

    pub async fn create(
        &self,
        public: Option<bool>,
        title: Option<String>,
    ) -> Result<RoomState, RoomError> {
        let open = public.unwrap_or_else(|| {
            self.0
                .settings
                .read(|s| s.room_access == sc_settings::RoomAccess::Public)
        });
        let title = title.and_then(|raw| {
            let clean = clean_title(&raw);
            (!clean.is_empty()).then_some(clean)
        });
        let api = self.0.api.clone();
        self.enter(
            move |profile| async move { api.create(profile, open, title).await },
            session_error,
        )
        .await
    }

    pub async fn join(&self, raw_code: &str) -> Result<RoomState, RoomError> {
        let Some(code) = normalize_code(raw_code) else {
            self.set_error(RoomError::InvalidCode);
            return Err(RoomError::InvalidCode);
        };
        let api = self.0.api.clone();
        self.enter(
            move |profile| async move { api.join(&code, profile).await },
            session_error,
        )
        .await
    }

    pub async fn join_open(&self, host_id: &str) -> Result<RoomState, RoomError> {
        let host_id = host_id.trim().to_owned();
        if host_id.is_empty() {
            self.set_error(RoomError::NotFound);
            return Err(RoomError::NotFound);
        }
        let api = self.0.api.clone();
        let result = self
            .enter(
                move |profile| async move { api.join_open(&host_id, profile).await },
                open_room_error,
            )
            .await;
        if let Err(err) = result {
            self.data().open.error = Some(err);
            self.publish_open();
            let weak = self.downgrade();
            self.0.runtime.spawn(async move {
                if let Some(rooms) = weak.upgrade() {
                    let _ = rooms.refresh_open().await;
                }
            });
            return Err(err);
        }
        result
    }

    pub async fn set_public(&self, open: bool) -> Result<RoomState, RoomError> {
        let (turn, code) = {
            let data = self.data();
            let Some(room) = &data.room else {
                return Err(RoomError::NotMember);
            };
            (data.generation, room.code.clone())
        };
        let timed = self
            .0
            .api
            .visibility(&code, open)
            .await
            .map_err(|error| session_error(&error))?;
        self.accept_timed(turn, timed, true, true);
        Ok(self.state())
    }

    pub async fn leave(&self) {
        let old_code = self.end_session(None);
        if let Some(code) = old_code {
            tracing::info!(room = %redact_code(&code), "[Rooms] leaving room");
            let _ = self.0.api.leave(&code).await;
        }
    }

    pub async fn refresh_open(&self) -> RoomOpenList {
        let token = self.current_token();
        let open_gen = {
            let mut data = self.data();
            if data.open.loading {
                return data.open.clone();
            }
            data.open.loading = true;
            data.open.error = None;
            data.open_token = token.clone();
            data.open_generation
        };
        self.publish_open();

        match self.0.api.open().await {
            Ok(rooms) => {
                let items = rooms.into_iter().map(open_room_item).collect();
                let mut data = self.data();
                if data.open_generation != open_gen || data.open_token != token {
                    return data.open.clone();
                }
                data.open.available = true;
                data.open.rooms = items;
                data.open.loaded = true;
                data.open.loading = false;
                data.open.failed = false;
                data.open.error = None;
            }
            Err(error) => {
                let missing = error.status() == Some(404);
                let kind = session_error(&error);
                let mut data = self.data();
                if data.open_generation != open_gen || data.open_token != token {
                    return data.open.clone();
                }
                if missing {
                    data.open.available = false;
                }
                data.open.loading = false;
                data.open.failed = true;
                data.open.error = Some(kind);
            }
        }
        self.publish_open();
        self.open_rooms_state()
    }

    pub fn set_open_watch(&self, watching: bool) {
        let token = self.current_token();
        {
            let mut data = self.data();
            if data.open.watching == watching {
                return;
            }
            data.open.watching = watching;
            data.open_token = token;
            stop_task(&mut data.open_task);
            if watching {
                let weak = self.downgrade();
                let delay = self.0.timing.open_refresh;
                let task = self.0.runtime.spawn(async move {
                    let Some(rooms) = weak.upgrade() else {
                        return;
                    };
                    let _ = rooms.refresh_open().await;
                    drop(rooms);
                    let mut tick = interval(delay);
                    tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
                    tick.tick().await;
                    loop {
                        tick.tick().await;
                        let Some(rooms) = weak.upgrade() else {
                            return;
                        };
                        let _ = rooms.refresh_open().await;
                    }
                });
                data.open_task = Some(task.abort_handle());
            }
        }
        self.publish_open();
    }

    pub(crate) fn set_error(&self, error: RoomError) {
        self.data().error = Some(error);
        self.publish_all();
    }

    pub(crate) fn profile(&self) -> WireProfile {
        let session = self.0.auth.session();
        match session.user {
            Some(profile) => WireProfile {
                name: profile.user.username,
                avatar_url: profile.user.avatar_url,
            },
            None => WireProfile {
                name: String::new(),
                avatar_url: None,
            },
        }
    }

    pub(crate) fn self_id(&self) -> Option<String> {
        let profile = self.0.auth.session().user?;
        profile_bare_id(&profile)
    }

    pub(crate) async fn wait_for_profile(
        &self,
        turn: u64,
        entered_token: &Option<String>,
    ) -> Result<Option<String>, RoomError> {
        if entered_token.is_none() {
            return Ok(None);
        }
        if let Some(id) = self.self_id() {
            return Ok(Some(id));
        }
        let mut bus = self.0.app_store.bus().subscribe();
        let mut tokens = self.0.auth.token();
        let deadline = tokio::time::Instant::now() + self.0.timing.profile_timeout;
        loop {
            if self.data().generation != turn {
                return Ok(None);
            }
            let current = self.current_token();
            if current != *entered_token {
                return match current {
                    None => Err(RoomError::SignIn),
                    Some(_) => Ok(None),
                };
            }
            if let Some(id) = self.self_id() {
                return Ok(Some(id));
            }
            let session = self.0.auth.session();
            if session.validated && !session.recovery.busy && session.user.is_none() {
                return Err(RoomError::NotReady);
            }
            let wait = async {
                tokio::select! {
                    change = bus.recv() => match change {
                        Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => true,
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => false,
                    },
                    changed = tokens.changed() => changed.is_ok(),
                    () = self.0.room_notify.notified() => true,
                }
            };
            match tokio::time::timeout_at(deadline, wait).await {
                Ok(true) => {}
                Ok(false) | Err(_) => return Err(RoomError::NotReady),
            }
        }
    }
}

pub(crate) fn profile_bare_id(profile: &sc_model::UserProfile) -> Option<String> {
    if let Some(part) = profile
        .user
        .urn
        .rsplit(':')
        .next()
        .filter(|part| !part.is_empty())
    {
        return Some(part.to_owned());
    }
    (profile.user.id > 0).then(|| profile.user.id.to_string())
}

#[cfg(test)]
#[path = "session_tests.rs"]
mod tests;

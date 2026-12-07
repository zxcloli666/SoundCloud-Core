use std::sync::{Arc, Weak};

use sc_app::{Change, Slice, Store, WINDOW_KEY, WindowState};
use sc_chat::CoreEvent;
use sc_chat_media::{MediaStatus, UploadChange};
use sc_net::{Net, NetEvent};
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::{Notify, broadcast, watch};

use crate::chat::{Chat, Inner};

const SETTINGS_KEY: &str = "settings.core";

pub(crate) fn start(
    chat: &Chat,
    store: &Store,
    _window: &Slice<WindowState>,
    net: &Net,
    events: UnboundedReceiver<CoreEvent>,
) {
    let weak = chat.weak();
    chat.0.runtime.observe(move |status| {
        if let Some(chat) = upgrade(&weak) {
            chat.status_changed(status);
        }
    });
    let handle = &chat.0.handle;
    handle.spawn(event_loop(chat.weak(), events));
    handle.spawn(list_loop(chat.weak(), chat.0.refresh.clone()));
    handle.spawn(window_loop(chat.weak(), store.bus().subscribe()));
    handle.spawn(drawing_loop(chat.weak(), chat.0.drawing.clone()));
    handle.spawn(net_loop(chat.weak(), net.subscribe()));
    let media = &chat.0.media;
    handle.spawn(upload_loop(
        chat.weak(),
        media.uploads().states().subscribe(),
    ));
    handle.spawn(download_loop(
        chat.weak(),
        media.downloads().states().subscribe(),
    ));
    if let Some(language) = store.get(SETTINGS_KEY) {
        chat.language_changed(language.value["language"].as_str().unwrap_or_default());
    }
}

fn upgrade(weak: &Weak<Inner>) -> Option<Chat> {
    weak.upgrade().map(Chat)
}

async fn event_loop(weak: Weak<Inner>, mut events: UnboundedReceiver<CoreEvent>) {
    while let Some(event) = events.recv().await {
        let Some(chat) = upgrade(&weak) else {
            return;
        };
        chat.on_event(event).await;
    }
}

async fn list_loop(weak: Weak<Inner>, refresh: Arc<Notify>) {
    loop {
        refresh.notified().await;
        let Some(chat) = upgrade(&weak) else {
            return;
        };
        chat.refresh_list().await;
    }
}

async fn window_loop(weak: Weak<Inner>, mut changes: broadcast::Receiver<Change>) {
    loop {
        let state = match changes.recv().await {
            Ok(Change::Slice(slice)) if &*slice.key == WINDOW_KEY => {
                serde_json::from_value::<WindowState>((*slice.value).clone()).ok()
            }
            Ok(Change::Slice(slice)) if &*slice.key == SETTINGS_KEY => {
                let Some(chat) = upgrade(&weak) else {
                    return;
                };
                chat.language_changed(slice.value["language"].as_str().unwrap_or_default());
                continue;
            }
            Ok(_) => continue,
            Err(RecvError::Lagged(_)) => {
                let Some(chat) = upgrade(&weak) else {
                    return;
                };
                Some(chat.0.window.get())
            }
            Err(RecvError::Closed) => return,
        };
        let Some(state) = state else {
            continue;
        };
        let Some(chat) = upgrade(&weak) else {
            return;
        };
        chat.window_changed(state.visible || state.focused);
        chat.window_moved(&state);
    }
}

async fn drawing_loop(weak: Weak<Inner>, mut drawing: watch::Receiver<bool>) {
    loop {
        if drawing.changed().await.is_err() {
            return;
        }
        if *drawing.borrow_and_update() {
            let Some(chat) = upgrade(&weak) else {
                return;
            };
            chat.on_drawing_shown();
        }
    }
}

async fn upload_loop(weak: Weak<Inner>, mut changes: broadcast::Receiver<UploadChange>) {
    if let Some(chat) = upgrade(&weak) {
        chat.uploads_resync();
    }
    loop {
        let change = changes.recv().await;
        let Some(chat) = upgrade(&weak) else {
            return;
        };
        match change {
            Ok(change) => chat.upload_moved(change),
            Err(RecvError::Lagged(_)) => chat.uploads_resync(),
            Err(RecvError::Closed) => return,
        }
    }
}

async fn download_loop(weak: Weak<Inner>, mut changes: broadcast::Receiver<MediaStatus>) {
    loop {
        let change = changes.recv().await;
        let Some(chat) = upgrade(&weak) else {
            return;
        };
        match change {
            Ok(status) => chat.picture_moved(&status),
            Err(RecvError::Lagged(_)) => chat.pictures_resync(),
            Err(RecvError::Closed) => return,
        }
    }
}

async fn net_loop(weak: Weak<Inner>, mut events: broadcast::Receiver<NetEvent>) {
    loop {
        let moved = match events.recv().await {
            Ok(NetEvent::EdgeConfigChanged(_)) | Err(RecvError::Lagged(_)) => true,
            Ok(_) => false,
            Err(RecvError::Closed) => return,
        };
        if !moved {
            continue;
        }
        let Some(chat) = upgrade(&weak) else {
            return;
        };
        chat.0.runtime.network_changed();
    }
}

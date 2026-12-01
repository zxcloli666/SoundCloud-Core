use std::sync::{Arc, Weak};

use sc_app::{Change, Slice, Store, WINDOW_KEY, WindowState};
use sc_chat::CoreEvent;
use sc_chat_runtime::Status;
use sc_net::{Net, NetEvent};
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::{Notify, broadcast, watch};

use crate::chat::{Chat, Inner};

pub(crate) fn start(
    chat: &Chat,
    store: &Store,
    window: &Slice<WindowState>,
    net: &Net,
    events: UnboundedReceiver<CoreEvent>,
) {
    let handle = &chat.0.handle;
    handle.spawn(status_loop(chat.weak(), chat.0.runtime.status()));
    handle.spawn(event_loop(chat.weak(), events));
    handle.spawn(list_loop(chat.weak(), chat.0.refresh.clone()));
    handle.spawn(window_loop(
        chat.weak(),
        window.clone(),
        store.bus().subscribe(),
    ));
    handle.spawn(net_loop(chat.weak(), net.subscribe()));
}

fn upgrade(weak: &Weak<Inner>) -> Option<Chat> {
    weak.upgrade().map(Chat)
}

async fn status_loop(weak: Weak<Inner>, mut status: watch::Receiver<Status>) {
    loop {
        if status.changed().await.is_err() {
            return;
        }
        let Some(chat) = upgrade(&weak) else {
            return;
        };
        chat.status_changed();
    }
}

async fn event_loop(weak: Weak<Inner>, mut events: UnboundedReceiver<CoreEvent>) {
    while let Some(event) = events.recv().await {
        let Some(chat) = upgrade(&weak) else {
            return;
        };
        chat.on_event(event);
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

async fn window_loop(
    weak: Weak<Inner>,
    window: Slice<WindowState>,
    mut changes: broadcast::Receiver<Change>,
) {
    loop {
        let state = match changes.recv().await {
            Ok(Change::Slice(slice)) if &*slice.key == WINDOW_KEY => {
                serde_json::from_value::<WindowState>((*slice.value).clone()).ok()
            }
            Ok(_) => continue,
            Err(RecvError::Lagged(_)) => Some(window.get()),
            Err(RecvError::Closed) => return,
        };
        let Some(state) = state else {
            continue;
        };
        let Some(chat) = upgrade(&weak) else {
            return;
        };
        chat.window_changed(state.visible || state.focused);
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

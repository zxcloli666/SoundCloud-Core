use sc_chat::{ChatError, ChatResult, ConvId, HistoryQuery, ThreadSnapshot, UserId};

use crate::Core;
use crate::bounds::OPEN_PAGE;

pub(super) fn snapshot(
    core: &Core,
    conversation_id: ConvId,
    typing: Vec<UserId>,
) -> ChatResult<ThreadSnapshot> {
    let conversation = core
        .store
        .conversation(conversation_id)?
        .ok_or(ChatError::NotFound)?;
    let latest = HistoryQuery {
        before: None,
        after: None,
        limit: OPEN_PAGE,
    };
    let page = core.store.messages(conversation_id, &latest)?;
    let mut messages = page.messages;
    messages.extend(core.outbox.pending(conversation_id)?);
    let pins = messages
        .iter()
        .filter(|message| message.pinned)
        .filter_map(|message| message.seq)
        .collect();
    Ok(ThreadSnapshot {
        conversation,
        more_before: page.more,
        marks: core.store.marks(conversation_id)?,
        pins,
        typing,
        draft: core.store.draft(conversation_id)?,
        messages,
    })
}

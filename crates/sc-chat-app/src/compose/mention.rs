use sc_chat::{Member, MemberState, UserRef};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

const QUERY_MAX: usize = 32;
const LIMIT: usize = 6;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct ChatMention {
    pub query: String,
    pub start: u32,
    pub candidates: Vec<UserRef>,
}

pub(crate) fn query_at(text: &str, caret: u32) -> Option<(String, u32)> {
    let units: Vec<u16> = text.encode_utf16().collect();
    let caret = (caret as usize).min(units.len());
    let head = String::from_utf16_lossy(&units[..caret]);
    let at = head.rfind('@')?;
    let query = &head[at + 1..];
    let word = query
        .chars()
        .all(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '-'));
    let free = head[..at]
        .chars()
        .next_back()
        .is_none_or(char::is_whitespace);
    if !word || !free || query.chars().count() > QUERY_MAX {
        return None;
    }
    let start = caret - query.encode_utf16().count() - 1;
    Some((query.to_owned(), start as u32))
}

pub(crate) fn candidates(people: &[UserRef], query: &str) -> Vec<UserRef> {
    let needle = query.to_lowercase();
    let starts: Vec<&UserRef> = people
        .iter()
        .filter(|user| user.name.to_lowercase().starts_with(&needle))
        .collect();
    let contains = people.iter().filter(|user| {
        !starts.iter().any(|start| start.id == user.id)
            && user.name.to_lowercase().contains(&needle)
    });
    starts
        .iter()
        .copied()
        .chain(contains)
        .take(LIMIT)
        .cloned()
        .collect()
}

pub(crate) fn people(members: &[Member], peer: Option<&UserRef>, me: Option<&str>) -> Vec<UserRef> {
    let mut people: Vec<UserRef> = members
        .iter()
        .filter(|member| member.state == MemberState::Active)
        .map(|member| member.user.clone())
        .collect();
    if people.is_empty()
        && let Some(peer) = peer
    {
        people.push(peer.clone());
    }
    people.retain(|user| Some(&*user.id) != me);
    people
}

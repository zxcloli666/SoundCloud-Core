use serde::{Deserialize, Serialize};

pub const BODY_MAX_CHARS: usize = 180;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SoundKind {
    #[default]
    Silent,
    Default,
    Message,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct Alert {
    pub id: String,
    pub title: Option<String>,
    pub body: String,
    pub sound: SoundKind,
    pub group: Option<String>,
}

pub fn cut_body(text: &str) -> String {
    let mut indices = text.char_indices();
    let Some((cut, _)) = indices.nth(BODY_MAX_CHARS - 1) else {
        return text.to_owned();
    };
    if indices.next().is_none() {
        return text.to_owned();
    }
    let mut out = text[..cut].trim_end().to_owned();
    out.push('…');
    out
}

pub fn one_line(text: &str) -> String {
    text.split(|ch: char| ch.is_whitespace() || ch.is_control())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

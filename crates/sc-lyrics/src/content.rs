use crate::own::OwnInput;
use crate::parse::{Parsed, has_text, parse_lrc};
use crate::wire::{AlignStatus, Source, Wire, WireStatus};

#[derive(Debug, Clone)]
pub(crate) struct Content {
    pub pending: bool,
    pub plain: Option<String>,
    pub lrc: Option<String>,
    pub words_lrc: Option<String>,
    pub lines: Vec<Parsed>,
    pub source: Source,
    pub language: Option<String>,
    pub own: bool,
    pub lrclib_id: Option<i64>,
    pub unsynced: bool,
    pub align_status: Option<AlignStatus>,
}

impl Content {
    pub fn none() -> Self {
        Self {
            pending: false,
            plain: None,
            lrc: None,
            words_lrc: None,
            lines: Vec::new(),
            source: Source::None,
            language: None,
            own: false,
            lrclib_id: None,
            unsynced: false,
            align_status: None,
        }
    }

    pub fn from_wire(wire: Wire, unsynced: bool) -> Self {
        let words = wire
            .synced_words
            .as_deref()
            .filter(|text| !text.is_empty())
            .map(parse_lrc)
            .unwrap_or_default();
        let has_words_text = has_text(&words);
        let lines = if has_words_text {
            words
        } else {
            wire.synced_lrc
                .as_deref()
                .filter(|text| !text.is_empty())
                .map(parse_lrc)
                .unwrap_or_default()
        };
        Self {
            pending: wire.status == WireStatus::Pending,
            plain: wire.plain_text,
            lrc: wire.synced_lrc,
            words_lrc: has_words_text.then_some(wire.synced_words).flatten(),
            lines: if has_text(&lines) { lines } else { Vec::new() },
            source: wire.source,
            language: wire.language,
            own: wire.own == Some(true),
            lrclib_id: wire.lrclib_id,
            unsynced,
            align_status: wire.align_status,
        }
    }

    pub fn local_own(input: &OwnInput, unsynced: bool) -> Self {
        let wire = Wire {
            synced_lrc: input.synced_lrc.clone(),
            synced_words: input.synced_words.clone(),
            plain_text: input.plain_text.clone(),
            source: if input.lrclib_id.is_some() {
                Source::Lrclib
            } else {
                Source::User
            },
            language: None,
            status: WireStatus::Found,
            own: Some(true),
            lrclib_id: input.lrclib_id,
            align_status: None,
        };
        Self::from_wire(wire, unsynced)
    }

    pub fn has_plain(&self) -> bool {
        self.plain
            .as_deref()
            .is_some_and(|text| !text.trim().is_empty())
    }

    pub fn edit_text(&self) -> String {
        self.words_lrc
            .as_deref()
            .filter(|text| !text.is_empty())
            .or_else(|| self.lrc.as_deref().filter(|text| !text.is_empty()))
            .or(self.plain.as_deref())
            .unwrap_or_default()
            .to_owned()
    }
}

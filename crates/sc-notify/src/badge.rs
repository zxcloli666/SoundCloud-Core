use serde::{Deserialize, Serialize};

pub const LABEL_MAX: u32 = 99;
pub const GLYPH_MAX: u32 = 9;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct BadgeState {
    pub count: u32,
    pub mention: bool,
}

impl BadgeState {
    pub const EMPTY: Self = Self {
        count: 0,
        mention: false,
    };

    pub const fn from_counts(unread: u32, mentions: u32) -> Self {
        Self {
            count: if unread >= mentions { unread } else { mentions },
            mention: mentions > 0,
        }
    }

    pub const fn has_unread(self) -> bool {
        self.count > 0
    }

    pub fn label(self) -> Option<String> {
        if self.count == 0 {
            return None;
        }
        let count = if self.count > LABEL_MAX {
            format!("{LABEL_MAX}+")
        } else {
            self.count.to_string()
        };
        Some(if self.mention {
            format!("@{count}")
        } else {
            count
        })
    }

    pub fn title(self, base: &str) -> String {
        match self.label() {
            Some(label) => format!("({label}) {base}"),
            None => base.to_owned(),
        }
    }

    pub fn glyph(self) -> Option<String> {
        match self.count {
            0 => None,
            _ if self.mention => Some("@".to_owned()),
            count if count > GLYPH_MAX => Some(format!("{GLYPH_MAX}+")),
            count => Some(count.to_string()),
        }
    }
}

pub trait Badge: Send + Sync {
    fn set(&self, state: BadgeState);
}

#[derive(Debug, Default, Clone, Copy)]
pub struct NoopBadge;

impl Badge for NoopBadge {
    fn set(&self, _state: BadgeState) {}
}

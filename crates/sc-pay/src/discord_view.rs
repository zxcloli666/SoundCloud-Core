use sc_i18n::{Lang, text};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::types::PayDiscordLink;

pub const DISCORD_COMMAND: &str = "/sc-link";

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PayDiscordView {
    pub linked: bool,
    pub name: String,
    pub initials: String,
    pub username: Option<String>,
    pub avatar_url: Option<String>,
    pub booster: bool,
    pub star_role: bool,
    pub command: String,
}

fn initials(name: &str) -> String {
    let mut parts = name.split_whitespace();
    let Some(first) = parts.next() else {
        return "?".to_string();
    };
    let mut out: String = first.chars().take(1).collect();
    out.extend(parts.next().and_then(|part| part.chars().next()));
    out.to_uppercase()
}

fn filled(value: &Option<String>) -> Option<&str> {
    value.as_deref().filter(|v| !v.is_empty())
}

pub(crate) fn discord_view(link: Option<&PayDiscordLink>, lang: Lang) -> PayDiscordView {
    let command = DISCORD_COMMAND.to_string();
    let Some(link) = link else {
        return PayDiscordView {
            command,
            ..PayDiscordView::default()
        };
    };
    let name = filled(&link.global_name)
        .or(filled(&link.username))
        .map_or_else(|| text(lang, "pay.discord_member"), str::to_string);
    PayDiscordView {
        linked: true,
        initials: initials(&name),
        name,
        username: filled(&link.username).map(str::to_string),
        avatar_url: filled(&link.avatar_url).map(str::to_string),
        booster: link.is_booster,
        star_role: link.has_star_role,
        command,
    }
}

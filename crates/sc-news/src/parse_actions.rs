use std::collections::{HashMap, HashSet};

use sc_i18n::Lang;
use serde_json::{Map, Value};

use crate::catalog::{
    NewsActionDef, NewsActionPayload, NewsChatTarget, NewsKind, NewsRoomTarget, NewsRouteTarget,
    NewsThemeMode,
};
use crate::model::NewsActionStyle;
use crate::parse_action_targets::{parse_page, parse_play, parse_setting, validate_page_param};
use crate::rules::{
    ACTIONS_COUNT_BANNER, ACTIONS_COUNT_DEFAULT, LABEL_MAX_CHARS, is_action_id, is_clean_text,
    is_entity_id, is_host_id, is_http_url, is_room_code, is_theme_id, is_uuid, parse_lang_key,
};

pub fn parse_actions(value: Option<&Value>, kind: NewsKind) -> Option<Vec<NewsActionDef>> {
    let Some(value) = value else {
        return Some(Vec::new());
    };
    let list = value.as_array()?;
    let max = match kind {
        NewsKind::Banner => ACTIONS_COUNT_BANNER,
        NewsKind::Chat | NewsKind::Announce => ACTIONS_COUNT_DEFAULT,
    };
    if list.len() > max {
        return None;
    }
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for entry in list {
        match parse_one_action(entry, &mut seen) {
            Some(action) => out.push(action),
            None => tracing::debug!("[News] skipping invalid or unknown action"),
        }
    }
    Some(out)
}

fn parse_one_action(value: &Value, seen: &mut HashSet<String>) -> Option<NewsActionDef> {
    let obj = value.as_object()?;
    let id = obj.get("id")?.as_str()?;
    if !is_action_id(id) || seen.contains(id) {
        return None;
    }
    let style = match obj.get("style") {
        None | Some(Value::Null) => NewsActionStyle::Secondary,
        Some(v) => match v.as_str()? {
            "primary" => NewsActionStyle::Primary,
            "secondary" => NewsActionStyle::Secondary,
            "ghost" => NewsActionStyle::Ghost,
            _ => return None,
        },
    };
    let label = parse_lang_map(obj.get("label")?, LABEL_MAX_CHARS)?;
    let kind = obj.get("type")?.as_str()?;
    let payload = match kind {
        "link" => parse_link(obj)?,
        "route" => NewsActionPayload::Route(parse_route(obj)?),
        "play" => NewsActionPayload::Play(parse_play(obj)?),
        _ => return None,
    };
    seen.insert(id.to_owned());
    Some(NewsActionDef {
        id: id.to_owned(),
        style,
        label,
        payload,
    })
}

fn parse_link(obj: &Map<String, Value>) -> Option<NewsActionPayload> {
    let url = obj.get("url")?.as_str()?;
    is_http_url(url).then(|| NewsActionPayload::Link {
        url: url.to_owned(),
    })
}

fn parse_route(obj: &Map<String, Value>) -> Option<NewsRouteTarget> {
    match obj.get("target")?.as_str()? {
        "page" => {
            let page = parse_page(obj.get("page")?.as_str()?)?;
            let param = match obj.get("param") {
                None | Some(Value::Null) => None,
                Some(v) => Some(v.as_str()?.to_owned()),
            };
            validate_page_param(page, param.as_deref())?;
            Some(NewsRouteTarget::Page { page, param })
        }
        "setting" => {
            let category = parse_setting(obj.get("category")?.as_str()?)?;
            let focus = optional_entity_id(obj.get("focus"))?;
            Some(NewsRouteTarget::Setting { category, focus })
        }
        "theme" => {
            let theme_id = obj.get("themeId")?.as_str()?;
            if !is_theme_id(theme_id) {
                return None;
            }
            let mode = match obj.get("mode") {
                None | Some(Value::Null) => NewsThemeMode::View,
                Some(v) => match v.as_str()? {
                    "view" => NewsThemeMode::View,
                    "try" => NewsThemeMode::Try,
                    "install" => NewsThemeMode::Install,
                    _ => return None,
                },
            };
            Some(NewsRouteTarget::Theme {
                theme_id: theme_id.to_owned(),
                mode,
            })
        }
        "star" => {
            let intent = match obj.get("intent") {
                None | Some(Value::Null) => None,
                Some(v) => {
                    let s = v.as_str()?;
                    Some(
                        matches!(
                            s,
                            "buy" | "extend" | "trial" | "gift" | "invite" | "confirm"
                        )
                        .then(|| s.to_owned())?,
                    )
                }
            };
            let plan = optional_entity_id(obj.get("plan"))?;
            let offer_id = optional_entity_id(obj.get("offerId"))?;
            Some(NewsRouteTarget::Star {
                intent,
                plan,
                offer_id,
            })
        }
        "chat" => {
            let chat = obj.get("chat")?;
            let target = if let Some(s) = chat.as_str() {
                match s {
                    "public" => NewsChatTarget::Public,
                    "news" => NewsChatTarget::News,
                    _ => return None,
                }
            } else {
                let id = chat.as_object()?.get("id")?.as_str()?;
                is_uuid(id).then(|| NewsChatTarget::Conv(id.to_owned()))?
            };
            Some(NewsRouteTarget::Chat(target))
        }
        "room" => {
            let code = obj.get("code").filter(|v| !v.is_null());
            let host_id = obj.get("hostId").filter(|v| !v.is_null());
            let open_list = obj.get("openList").filter(|v| !v.is_null());
            let count = [code.is_some(), host_id.is_some(), open_list.is_some()]
                .into_iter()
                .filter(|&x| x)
                .count();
            if count != 1 {
                return None;
            }
            if let Some(v) = code {
                let s = v.as_str()?;
                return is_room_code(s)
                    .then(|| NewsRouteTarget::Room(NewsRoomTarget::Code(s.to_owned())));
            }
            if let Some(v) = host_id {
                let s = v.as_str()?;
                return is_host_id(s)
                    .then(|| NewsRouteTarget::Room(NewsRoomTarget::HostId(s.to_owned())));
            }
            if open_list.and_then(Value::as_bool) == Some(true) {
                return Some(NewsRouteTarget::Room(NewsRoomTarget::OpenList));
            }
            None
        }
        _ => None,
    }
}

pub fn parse_lang_map(value: &Value, max_chars: usize) -> Option<HashMap<Lang, String>> {
    let map = value.as_object()?;
    if map.is_empty() {
        return None;
    }
    let mut out = HashMap::with_capacity(map.len());
    for (k, v) in map {
        let Some(lang) = parse_lang_key(k) else {
            continue;
        };
        let text = v.as_str()?;
        if !is_clean_text(text, max_chars) {
            return None;
        }
        out.insert(lang, text.to_owned());
    }
    (!out.is_empty()).then_some(out)
}

fn optional_entity_id(value: Option<&Value>) -> Option<Option<String>> {
    match value {
        None | Some(Value::Null) => Some(None),
        Some(v) => {
            let s = v.as_str()?;
            is_entity_id(s).then(|| Some(s.to_owned()))
        }
    }
}

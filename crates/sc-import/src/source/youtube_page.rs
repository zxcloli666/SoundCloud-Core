use std::collections::HashSet;

use serde_json::Value;

pub(super) struct Entry {
    pub id: String,
    pub title: String,
    pub channel: String,
    pub duration_ms: Option<u64>,
}

fn runs_text(value: &Value) -> Option<String> {
    if let Some(text) = value["simpleText"]
        .as_str()
        .or_else(|| value["content"].as_str())
    {
        return Some(text.to_string());
    }
    let joined: String = value["runs"]
        .as_array()?
        .iter()
        .filter_map(|run| run["text"].as_str())
        .collect();
    (!joined.is_empty()).then_some(joined)
}

pub(super) fn clock_ms(text: &str) -> Option<u64> {
    text.split(':')
        .map(|part| part.trim().parse::<u64>().ok())
        .try_fold(0u64, |acc, part| Some(acc * 60 + part?))
        .map(|secs| secs * 1000)
}

fn entry_of(renderer: &Value, panel: bool) -> Option<Entry> {
    let id = renderer["videoId"].as_str()?.to_string();
    if renderer["isPlayable"].as_str() == Some("false") {
        return None;
    }
    let (channel, duration_ms) = if panel {
        let channel = runs_text(&renderer["longBylineText"])
            .or_else(|| runs_text(&renderer["shortBylineText"]));
        (
            channel,
            runs_text(&renderer["lengthText"]).and_then(|text| clock_ms(&text)),
        )
    } else {
        let secs = renderer["lengthSeconds"]
            .as_str()
            .and_then(|s| s.parse::<u64>().ok());
        (
            runs_text(&renderer["shortBylineText"]),
            secs.map(|s| s * 1000),
        )
    };
    Some(Entry {
        id,
        title: runs_text(&renderer["title"]).unwrap_or_default(),
        channel: channel.unwrap_or_default(),
        duration_ms: duration_ms.filter(|ms| *ms > 0),
    })
}

pub(super) fn collect(
    value: &Value,
    entries: &mut Vec<Entry>,
    seen: &mut HashSet<String>,
    tokens: &mut Vec<String>,
) {
    match value {
        Value::Object(map) => {
            for (key, inner) in map {
                let panel = key == "playlistPanelVideoRenderer";
                if panel || key == "playlistVideoRenderer" {
                    if let Some(entry) =
                        entry_of(inner, panel).filter(|e| seen.insert(e.id.clone()))
                    {
                        entries.push(entry);
                    }
                    continue;
                }
                if key == "continuationCommand"
                    && let Some(token) = inner["token"].as_str()
                {
                    tokens.push(token.to_string());
                }
                collect(inner, entries, seen, tokens);
            }
        }
        Value::Array(list) => list
            .iter()
            .for_each(|inner| collect(inner, entries, seen, tokens)),
        _ => {}
    }
}

pub(super) fn playlist_title(page: &Value) -> Option<String> {
    page.pointer("/metadata/playlistMetadataRenderer/title")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| runs_text(page.pointer("/header/playlistHeaderRenderer/title")?))
        .or_else(|| {
            page.pointer("/header/pageHeaderRenderer/pageTitle")?
                .as_str()
                .map(str::to_string)
        })
}

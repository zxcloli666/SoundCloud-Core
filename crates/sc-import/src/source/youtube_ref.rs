use super::parse_url;

#[derive(Debug, PartialEq, Eq)]
pub enum YtRef {
    Video(String),
    Playlist(String),
}

fn is_video_id(raw: &str) -> bool {
    raw.len() == 11
        && raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn is_list_id(raw: &str) -> bool {
    raw.len() >= 10
        && !raw.starts_with("RD")
        && raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

pub fn parse(input: &str) -> Option<YtRef> {
    let raw = input.trim();
    let url = parse_url(raw)?;
    let host = url.host_str()?.to_ascii_lowercase();
    let host = host.trim_start_matches("www.").trim_start_matches("m.");
    if !matches!(
        host,
        "youtube.com" | "music.youtube.com" | "youtu.be" | "youtube-nocookie.com"
    ) {
        return None;
    }
    let query = |key: &str| {
        url.query_pairs()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.into_owned())
    };
    let path = url.path().trim_matches('/');
    let list = query("list").filter(|list| is_list_id(list));
    let video = if host == "youtu.be" {
        path.split('/').next().map(str::to_string)
    } else if let Some(rest) = ["shorts/", "embed/", "live/"]
        .iter()
        .find_map(|prefix| path.strip_prefix(prefix))
    {
        rest.split('/').next().map(str::to_string)
    } else {
        query("v")
    }
    .filter(|id| is_video_id(id));

    let browsed = path.strip_prefix("browse/VL").map(str::to_string);
    match (list, video, browsed) {
        (_, _, Some(id)) => Some(YtRef::Playlist(id)),
        (Some(list), _, _) if path == "playlist" || list.starts_with("OLAK") => {
            Some(YtRef::Playlist(list))
        }
        (_, Some(video), _) => Some(YtRef::Video(video)),
        (Some(list), None, _) => Some(YtRef::Playlist(list)),
        _ => None,
    }
}

#[cfg(test)]
#[path = "youtube_tests.rs"]
mod tests;

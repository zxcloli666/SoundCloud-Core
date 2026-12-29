use sc_model::{Track, canonical_track_urn};

#[derive(Clone)]
pub(super) struct Song {
    pub id: String,
    pub artist: String,
    pub work: String,
    pub isrc: Option<String>,
    pub genre: Option<String>,
    pub tag: Option<String>,
    pub version: bool,
    pub language: Option<String>,
}

fn words(s: &str) -> String {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

impl Song {
    pub fn new(t: &Track) -> Self {
        let id = canonical_track_urn(&t.urn).unwrap_or_else(|| t.urn.trim().to_owned());
        let credit = t
            .enrichment
            .as_ref()
            .and_then(|e| e.primary_artist.as_ref());
        let artist = credit
            .map(|a| a.id.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(&t.user.urn);
        let artist = if artist.is_empty() {
            format!("user:{}", t.user.id)
        } else {
            artist.to_owned()
        };
        let title = words(&t.title);
        let mut version = false;
        let mut base = Vec::new();
        for token in title.split_whitespace() {
            if matches!(
                token,
                "remix"
                    | "rmx"
                    | "ремикс"
                    | "slowed"
                    | "nightcore"
                    | "sped"
                    | "speedup"
                    | "bootleg"
                    | "reverb"
                    | "edit"
                    | "flip"
            ) {
                version = true;
                break;
            }
            if !matches!(
                token,
                "official" | "audio" | "lyrics" | "video" | "original"
            ) {
                base.push(token);
            }
        }
        let mut name = base.join(" ");
        if version
            && let Some((before, _)) = t.title.split_once(['(', '['])
            && !before.trim().is_empty()
        {
            name = words(before);
        }
        let artist_name = words(credit.map_or(&t.user.username, |a| &a.name));
        let work = if name.is_empty() {
            id.clone()
        } else if let Some((author, _)) = [" - ", " \u{2013} ", " \u{2014} "]
            .iter()
            .find_map(|sep| t.title.split_once(sep))
        {
            let author = words(author);
            let name = name.strip_prefix(&author).unwrap_or(&name).trim();
            format!("{author}|{name}")
        } else {
            format!("{artist_name}|{name}")
        };
        let language = t
            .language
            .as_deref()
            .and_then(|s| s.trim().split(['-', '_']).next())
            .filter(|s| s.len() == 2 && s.chars().all(|c| c.is_ascii_alphabetic()))
            .map(str::to_ascii_lowercase);
        Self {
            id,
            artist,
            work,
            version,
            language,
            isrc: t
                .publisher_metadata
                .as_ref()
                .and_then(|m| m.isrc.as_ref())
                .map(|s| words(s).replace(' ', ""))
                .filter(|s| s.len() == 12),
            genre: t.genre.as_deref().map(words).filter(|s| !s.is_empty()),
            tag: t
                .tag_list
                .as_deref()
                .and_then(|s| s.split_whitespace().next())
                .map(words)
                .filter(|s| !s.is_empty()),
        }
    }

    pub fn matches(&self, other: &Self) -> bool {
        self.id == other.id
            || self.work == other.work
            || (self.isrc.is_some() && self.isrc == other.isrc)
    }
}

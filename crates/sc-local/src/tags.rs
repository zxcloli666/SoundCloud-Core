use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

use symphonia::core::formats::FormatOptions;
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::{MetadataOptions, MetadataRevision, StandardTagKey, StandardVisualKey};
use symphonia::core::probe::Hint;

use crate::covers::MAX_COVER_BYTES;
use crate::fs::{LocalFile, LocalFs};
use crate::types::LocalFailReason;

#[derive(Debug, Clone)]
pub(crate) struct Cover {
    pub extension: &'static str,
    pub data: Vec<u8>,
    front: bool,
}

#[derive(Debug, Default)]
pub(crate) struct Tags {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub genre: Option<String>,
    pub year: Option<u32>,
    pub track_number: Option<u32>,
    pub duration_ms: Option<u64>,
    pub cover: Option<Cover>,
}

struct Source(Box<dyn LocalFile>);

impl Read for Source {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.read(buf)
    }
}

impl Seek for Source {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        self.0.seek(pos)
    }
}

impl MediaSource for Source {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        self.0.byte_len()
    }
}

impl Tags {
    fn absorb(&mut self, revision: &MetadataRevision) {
        for tag in revision.tags() {
            let Some(key) = tag.std_key else { continue };
            let raw = tag.value.to_string();
            let value = raw.trim();
            if value.is_empty() {
                continue;
            }
            let slot = match key {
                StandardTagKey::TrackTitle => &mut self.title,
                StandardTagKey::Artist => &mut self.artist,
                StandardTagKey::Album => &mut self.album,
                StandardTagKey::AlbumArtist => &mut self.album_artist,
                StandardTagKey::Genre => &mut self.genre,
                StandardTagKey::Date | StandardTagKey::OriginalDate => {
                    self.year = self.year.or_else(|| parse_year(value));
                    continue;
                }
                StandardTagKey::TrackNumber => {
                    self.track_number = self.track_number.or_else(|| leading_number(value));
                    continue;
                }
                _ => continue,
            };
            if slot.is_none() {
                *slot = Some(value.to_string());
            }
        }

        for visual in revision.visuals() {
            if visual.data.is_empty() || visual.data.len() > MAX_COVER_BYTES {
                continue;
            }
            let Some(extension) = detect_cover_extension(&visual.data, &visual.media_type) else {
                continue;
            };
            let front = visual.usage == Some(StandardVisualKey::FrontCover);
            if self.cover.as_ref().is_some_and(|c| c.front || !front) {
                continue;
            }
            self.cover = Some(Cover {
                extension,
                data: visual.data.to_vec(),
                front,
            });
        }
    }
}

pub(crate) fn read(fs: &dyn LocalFs, path: &Path) -> Result<Tags, LocalFailReason> {
    let file = fs.read(path).map_err(|_| LocalFailReason::Unreadable)?;
    let stream = MediaSourceStream::new(Box::new(Source(file)), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let mut probed = symphonia::default::get_probe()
        .format(
            &hint,
            stream,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .map_err(|_| LocalFailReason::Corrupt)?;

    let mut tags = Tags::default();
    if let Some(revision) = probed.metadata.get().as_ref().and_then(|m| m.current()) {
        tags.absorb(revision);
    }
    if let Some(revision) = probed.format.metadata().current() {
        tags.absorb(revision);
    }

    tags.duration_ms = probed.format.default_track().and_then(|track| {
        let params = &track.codec_params;
        let frames = params.n_frames.filter(|&n| n > 0)?;
        if let Some(base) = params.time_base {
            let time = base.calc_time(frames);
            let frac_ms = (time.frac * 1000.0).round().max(0.0) as u64;
            return Some(time.seconds.saturating_mul(1000).saturating_add(frac_ms));
        }
        let rate = u64::from(params.sample_rate?);
        (rate > 0).then(|| frames.saturating_mul(1000) / rate)
    });

    Ok(tags)
}

fn leading_number(value: &str) -> Option<u32> {
    let digits: String = value.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok().filter(|&n| n > 0)
}

fn parse_year(value: &str) -> Option<u32> {
    for part in value.split(|c: char| !c.is_ascii_digit()) {
        if part.len() == 4
            && let Ok(year) = part.parse::<u32>()
            && (1000..=9999).contains(&year)
        {
            return Some(year);
        }
    }
    None
}

fn detect_cover_extension(data: &[u8], media_type: &str) -> Option<&'static str> {
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some("png");
    }
    if data.len() >= 3 && data[0] == 0xff && data[1] == 0xd8 && data[2] == 0xff {
        return Some("jpg");
    }
    if data.len() >= 12 && &data[..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        return Some("webp");
    }
    if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
        return Some("gif");
    }
    match media_type.trim().to_ascii_lowercase().as_str() {
        "image/png" => Some("png"),
        "image/jpeg" | "image/jpg" => Some("jpg"),
        "image/webp" => Some("webp"),
        "image/gif" => Some("gif"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leading_number_and_year_parse_common_tag_formats() {
        assert_eq!(leading_number("3/12"), Some(3));
        assert_eq!(leading_number("0"), None);
        assert_eq!(leading_number("abc"), None);
        assert_eq!(parse_year("2021-04-01"), Some(2021));
        assert_eq!(parse_year("01/04/2021"), Some(2021));
        assert_eq!(parse_year("99"), None);
    }

    #[test]
    fn detect_cover_prefers_magic_bytes() {
        assert_eq!(
            detect_cover_extension(b"\x89PNG\r\n\x1a\nxxxx", "image/jpeg"),
            Some("png")
        );
        assert_eq!(
            detect_cover_extension(&[0xff, 0xd8, 0xff, 0xe0], ""),
            Some("jpg")
        );
        assert_eq!(detect_cover_extension(b"not an image", "text/plain"), None);
    }
}

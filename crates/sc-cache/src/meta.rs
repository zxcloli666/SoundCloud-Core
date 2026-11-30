use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::audio::duration_ok;

const META_EXT: &str = ".meta.json";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(rename_all = "lowercase")]
pub enum PlaybackQuality {
    Uq,
    Hq,
    Sq,
}

impl PlaybackQuality {
    pub fn parse(label: &str) -> Option<Self> {
        match label {
            "uq" => Some(Self::Uq),
            "hq" => Some(Self::Hq),
            "sq" => Some(Self::Sq),
            _ => None,
        }
    }

    pub fn from_label(label: Option<&str>) -> Self {
        label.and_then(Self::parse).unwrap_or(Self::Sq)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Uq => "uq",
            Self::Hq => "hq",
            Self::Sq => "sq",
        }
    }

    pub fn rank(self) -> u8 {
        match self {
            Self::Uq => 2,
            Self::Hq => 1,
            Self::Sq => 0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(rename_all = "lowercase")]
pub enum DownloadSource {
    Storage,
    Anon,
    Direct,
    Api,
}

impl DownloadSource {
    pub fn label(self) -> &'static str {
        match self {
            Self::Storage => "storage",
            Self::Anon => "anon",
            Self::Direct => "direct",
            Self::Api => "api",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Metadata {
    pub quality: PlaybackQuality,
    #[serde(default)]
    pub source: Option<DownloadSource>,
    #[serde(default)]
    pub liked: bool,
    #[serde(default)]
    pub expected_duration_ms: Option<u64>,
    #[serde(default)]
    pub duration_ms: Option<u64>,
}

impl Metadata {
    pub(crate) fn fresh(quality: PlaybackQuality, source: DownloadSource) -> Self {
        Self {
            quality,
            source: Some(source),
            liked: false,
            expected_duration_ms: None,
            duration_ms: None,
        }
    }

    pub(crate) fn bare(liked: bool, expected_duration_ms: Option<u64>) -> Self {
        Self {
            quality: PlaybackQuality::Sq,
            source: None,
            liked,
            expected_duration_ms,
            duration_ms: None,
        }
    }
}

pub(crate) fn meta_duration_ok(meta: Option<&Metadata>) -> bool {
    match meta.and_then(|meta| meta.duration_ms.zip(meta.expected_duration_ms)) {
        Some((actual, expected)) => duration_ok(actual, expected),
        None => true,
    }
}

pub(crate) fn meta_path(path: &Path) -> PathBuf {
    PathBuf::from(format!("{}{META_EXT}", path.display()))
}

pub(crate) fn remove_meta(path: &Path) {
    std::fs::remove_file(meta_path(path)).ok();
}

pub(crate) fn read_meta(path: &Path) -> Option<Metadata> {
    let raw = std::fs::read_to_string(meta_path(path)).ok()?;
    serde_json::from_str(&raw).ok()
}

pub(crate) fn write_meta_sync(path: &Path, meta: &Metadata) {
    let Ok(raw) = serde_json::to_vec(meta) else {
        return;
    };
    let target = meta_path(path);
    let temp = PathBuf::from(format!("{}.tmp", target.display()));
    let written = std::fs::write(&temp, raw).is_ok();
    if !written || std::fs::rename(&temp, &target).is_err() {
        std::fs::remove_file(&temp).ok();
    }
}

pub(crate) async fn write_meta(path: &Path, meta: &Metadata) {
    let path = path.to_path_buf();
    let meta = meta.clone();
    let _ = tokio::task::spawn_blocking(move || write_meta_sync(&path, &meta)).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_round_trip_and_unknown_ones_fall_to_sq() {
        for quality in [
            PlaybackQuality::Uq,
            PlaybackQuality::Hq,
            PlaybackQuality::Sq,
        ] {
            assert_eq!(PlaybackQuality::parse(quality.label()), Some(quality));
        }
        assert_eq!(PlaybackQuality::from_label(Some("lq")), PlaybackQuality::Sq);
        assert_eq!(PlaybackQuality::from_label(None), PlaybackQuality::Sq);
        assert!(PlaybackQuality::Uq.rank() > PlaybackQuality::Hq.rank());
        assert!(PlaybackQuality::Hq.rank() > PlaybackQuality::Sq.rank());
    }

    #[test]
    fn old_meta_files_without_the_newer_fields_still_read() {
        let dir = tempfile::tempdir().unwrap();
        let audio = dir.path().join("soundcloud_tracks_1.audio");
        std::fs::write(meta_path(&audio), br#"{"quality":"hq","source":"api"}"#).unwrap();
        let meta = read_meta(&audio).unwrap();
        assert_eq!(meta.quality, PlaybackQuality::Hq);
        assert_eq!(meta.source, Some(DownloadSource::Api));
        assert!(!meta.liked);
        assert_eq!(meta.duration_ms, None);
    }

    #[test]
    fn a_meta_write_leaves_no_temp_file() {
        let dir = tempfile::tempdir().unwrap();
        let audio = dir.path().join("soundcloud_tracks_1.audio");
        write_meta_sync(&audio, &Metadata::bare(true, Some(5)));
        assert_eq!(read_meta(&audio), Some(Metadata::bare(true, Some(5))));
        let names: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names.len(), 1);
        remove_meta(&audio);
        assert_eq!(read_meta(&audio), None);
    }

    #[test]
    fn only_a_recorded_short_probe_fails_the_length_check() {
        let mut meta = Metadata::bare(false, Some(181_000));
        assert!(meta_duration_ok(Some(&meta)));
        meta.duration_ms = Some(30_000);
        assert!(!meta_duration_ok(Some(&meta)));
        meta.duration_ms = Some(180_000);
        assert!(meta_duration_ok(Some(&meta)));
        assert!(meta_duration_ok(None));
    }
}

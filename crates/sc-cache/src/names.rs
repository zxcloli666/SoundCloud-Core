use std::path::Path;

use sc_model::track_urn_from_storage_name;

const AUDIO_EXT: &str = "audio";

pub(crate) fn urn_to_filename(urn: &str) -> String {
    format!("{}.{AUDIO_EXT}", urn.replace(':', "_"))
}

pub(crate) fn filename_to_urn(filename: &str) -> Option<String> {
    let stem = filename.strip_suffix(".audio")?;
    track_urn_from_storage_name(stem)
}

pub(crate) fn is_audio_cache_file(path: &Path) -> bool {
    path.extension().and_then(|ext| ext.to_str()) == Some(AUDIO_EXT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filename_to_urn_decodes_only_canonical_track_files() {
        assert_eq!(
            filename_to_urn("soundcloud_tracks_42.audio").as_deref(),
            Some("soundcloud:tracks:42")
        );
        for name in [
            "42.audio",
            "soundcloud_tracks_42",
            "soundcloud_tracks_042.audio",
            "soundcloud_users_42.audio",
            "soundcloud_tracks_42.audio.meta.json",
        ] {
            assert_eq!(filename_to_urn(name), None, "{name:?}");
        }
    }

    #[test]
    fn a_urn_round_trips_through_its_file_name() {
        let urn = "soundcloud:tracks:7";
        assert_eq!(filename_to_urn(&urn_to_filename(urn)).as_deref(), Some(urn));
        assert!(is_audio_cache_file(Path::new(
            "a/soundcloud_tracks_7.audio"
        )));
        assert!(!is_audio_cache_file(Path::new(
            "a/soundcloud_tracks_7.audio.meta.json"
        )));
    }
}

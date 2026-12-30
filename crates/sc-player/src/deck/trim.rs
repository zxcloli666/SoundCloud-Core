use sc_settings::{Settings, TRACK_TRIM_MIN_MS};

const MIN_SEGMENT_SEC: f64 = TRACK_TRIM_MIN_MS as f64 / 1000.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ActiveTrim {
    pub start: f64,
    pub end: Option<f64>,
}

pub(crate) fn resolve_trim(
    settings: &Settings,
    in_room: bool,
    urn: &str,
    duration: f64,
) -> Option<ActiveTrim> {
    if in_room || !duration.is_finite() || duration <= MIN_SEGMENT_SEC {
        return None;
    }
    let trim = settings.track_trims.get(urn)?.normalized()?;
    let raw_start = trim.start_ms.map_or(0.0, |ms| f64::from(ms) / 1000.0);
    let max_start = (duration - MIN_SEGMENT_SEC).max(0.0);
    let start = if raw_start >= max_start {
        0.0
    } else {
        raw_start
    };
    let end = trim
        .end_ms
        .map(|ms| f64::from(ms) / 1000.0)
        .filter(|&end| end > start + MIN_SEGMENT_SEC && end < duration);
    if start <= 0.0 && end.is_none() {
        return None;
    }
    Some(ActiveTrim { start, end })
}

pub(crate) fn trim_start_for(settings: &Settings, in_room: bool, urn: &str, duration: f64) -> f64 {
    resolve_trim(settings, in_room, urn, duration).map_or(0.0, |trim| trim.start)
}

#[cfg(test)]
mod tests {
    use sc_settings::{Settings, TrackTrim};

    use super::{ActiveTrim, resolve_trim, trim_start_for};

    fn with_trim(urn: &str, start_ms: Option<u32>, end_ms: Option<u32>) -> Settings {
        let mut settings = Settings::default();
        settings
            .track_trims
            .insert(urn.to_owned(), TrackTrim { start_ms, end_ms });
        settings
    }

    #[test]
    fn room_mode_bypasses_trim() {
        let settings = with_trim("soundcloud:tracks:1", Some(10_000), Some(60_000));
        assert_eq!(
            resolve_trim(&settings, true, "soundcloud:tracks:1", 180.0),
            None
        );
        assert_eq!(
            trim_start_for(&settings, true, "soundcloud:tracks:1", 180.0),
            0.0
        );
    }

    #[test]
    fn resolves_valid_start_and_end_bounds() {
        let settings = with_trim("soundcloud:tracks:1", Some(12_500), Some(95_000));
        assert_eq!(
            resolve_trim(&settings, false, "soundcloud:tracks:1", 180.0),
            Some(ActiveTrim {
                start: 12.5,
                end: Some(95.0),
            })
        );
    }

    #[test]
    fn drops_end_beyond_duration_and_invalid_start() {
        let end_past = with_trim("soundcloud:tracks:1", Some(5_000), Some(200_000));
        assert_eq!(
            resolve_trim(&end_past, false, "soundcloud:tracks:1", 180.0),
            Some(ActiveTrim {
                start: 5.0,
                end: None,
            })
        );

        let start_past = with_trim("soundcloud:tracks:1", Some(190_000), None);
        assert_eq!(
            resolve_trim(&start_past, false, "soundcloud:tracks:1", 180.0),
            None
        );
    }
}

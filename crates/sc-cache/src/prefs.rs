use crate::meta::PlaybackQuality;

pub const AUDIO_CACHE_OFF: i32 = -1;
pub const CACHE_UNLIMITED: i32 = 0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StreamMode {
    #[default]
    Auto,
    Sq,
    Hq,
    Uq,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prefs {
    pub audio_limit_mb: i32,
    pub image_limit_mb: i32,
    pub stream_mode: StreamMode,
    pub hover_preload: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            audio_limit_mb: 1024,
            image_limit_mb: 1024,
            stream_mode: StreamMode::Auto,
            hover_preload: true,
        }
    }
}

impl Prefs {
    pub fn requested_quality(&self, premium: bool) -> PlaybackQuality {
        match self.stream_mode {
            StreamMode::Sq => PlaybackQuality::Sq,
            StreamMode::Hq => PlaybackQuality::Hq,
            StreamMode::Auto | StreamMode::Uq if !premium => PlaybackQuality::Hq,
            StreamMode::Auto | StreamMode::Uq => PlaybackQuality::Uq,
        }
    }

    pub fn hover_preload_on(&self) -> bool {
        self.hover_preload && self.audio_limit_mb != AUDIO_CACHE_OFF
    }

    pub fn wants_upgrade(&self) -> bool {
        matches!(self.stream_mode, StreamMode::Hq | StreamMode::Uq)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LimitAction {
    PurgePlayed,
    Nothing,
    Trim { limit_mb: u64 },
}

pub(crate) fn limit_action(limit_mb: i32) -> LimitAction {
    match limit_mb {
        limit if limit < 0 => LimitAction::PurgePlayed,
        0 => LimitAction::Nothing,
        limit => LimitAction::Trim {
            limit_mb: limit as u64,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_limit_picks_purge_nothing_or_trim() {
        assert_eq!(limit_action(AUDIO_CACHE_OFF), LimitAction::PurgePlayed);
        assert_eq!(limit_action(-5), LimitAction::PurgePlayed);
        assert_eq!(limit_action(CACHE_UNLIMITED), LimitAction::Nothing);
        assert_eq!(limit_action(2048), LimitAction::Trim { limit_mb: 2048 });
    }

    #[test]
    fn the_asked_quality_follows_the_mode_and_premium() {
        let mode = |stream_mode| Prefs {
            stream_mode,
            ..Prefs::default()
        };
        assert_eq!(
            mode(StreamMode::Sq).requested_quality(true),
            PlaybackQuality::Sq
        );
        assert_eq!(
            mode(StreamMode::Sq).requested_quality(false),
            PlaybackQuality::Sq
        );
        assert_eq!(
            mode(StreamMode::Hq).requested_quality(true),
            PlaybackQuality::Hq
        );
        assert_eq!(
            mode(StreamMode::Auto).requested_quality(false),
            PlaybackQuality::Hq
        );
        assert_eq!(
            mode(StreamMode::Uq).requested_quality(false),
            PlaybackQuality::Hq
        );
        assert_eq!(
            mode(StreamMode::Auto).requested_quality(true),
            PlaybackQuality::Uq
        );
        assert_eq!(
            mode(StreamMode::Uq).requested_quality(true),
            PlaybackQuality::Uq
        );
    }

    #[test]
    fn hovering_preloads_only_with_the_setting_on_and_the_cache_not_off() {
        let prefs = |hover_preload, audio_limit_mb| Prefs {
            hover_preload,
            audio_limit_mb,
            ..Prefs::default()
        };
        assert!(prefs(true, 1024).hover_preload_on());
        assert!(prefs(true, CACHE_UNLIMITED).hover_preload_on());
        assert!(!prefs(false, 1024).hover_preload_on());
        assert!(!prefs(true, AUDIO_CACHE_OFF).hover_preload_on());
    }

    #[test]
    fn only_the_fixed_quality_modes_want_an_upgrade() {
        let mode = |stream_mode| Prefs {
            stream_mode,
            ..Prefs::default()
        };
        assert!(mode(StreamMode::Hq).wants_upgrade());
        assert!(mode(StreamMode::Uq).wants_upgrade());
        assert!(!mode(StreamMode::Auto).wants_upgrade());
        assert!(!mode(StreamMode::Sq).wants_upgrade());
    }
}

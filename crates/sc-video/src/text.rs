use sc_i18n::{Lang, text, text_with};
use sc_settings::VideoKind;

use crate::types::VideoStatus;

pub fn status_label(lang: Lang, status: VideoStatus) -> String {
    let key = match status {
        VideoStatus::Off | VideoStatus::Ready => "video.title",
        VideoStatus::NoCodec => "video.no_codec",
        VideoStatus::None => "video.none",
        VideoStatus::Loading => "video.loading",
        VideoStatus::Failed => "video.failed",
    };
    text(lang, key)
}

pub fn kind_label(lang: Lang, kind: VideoKind) -> String {
    let key = match kind {
        VideoKind::Clip => "video.clip",
        VideoKind::Loop => "video.loop",
        VideoKind::Generated => "video.generated",
    };
    text(lang, key)
}

pub fn badge_label(lang: Lang, kind: VideoKind) -> String {
    let kind_key = match kind {
        VideoKind::Clip => "video.badge_clip",
        VideoKind::Loop => "video.badge_loop",
        VideoKind::Generated => "video.badge_generated",
    };
    let word = text(lang, kind_key);
    text_with(lang, "video.badge", &[("kind", &word)])
}

#[cfg(test)]
mod tests {
    use sc_i18n::Lang;
    use sc_settings::VideoKind;

    use super::{badge_label, kind_label, status_label};
    use crate::types::VideoStatus;

    #[test]
    fn all_languages_resolve_video_strings() {
        for lang in Lang::ALL {
            assert!(!status_label(lang, VideoStatus::Loading).starts_with("video."));
            assert!(!status_label(lang, VideoStatus::NoCodec).starts_with("video."));
            assert!(!kind_label(lang, VideoKind::Clip).starts_with("video."));
            assert!(!badge_label(lang, VideoKind::Generated).contains("{kind}"));
        }
        assert_eq!(status_label(Lang::Es, VideoStatus::NoCodec), "Sin H.264");
        assert_eq!(status_label(Lang::Fr, VideoStatus::NoCodec), "Sans H.264");
    }
}

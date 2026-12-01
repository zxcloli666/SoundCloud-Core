use std::collections::HashSet;

use sc_model::TrackVideo;
use sc_settings::VideoKind;

use crate::source::SourceRule;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickedVideo {
    pub kind: VideoKind,
    pub url: String,
    pub offset_ms: i64,
    pub r#loop: bool,
}

pub fn parse_kind(raw: &str) -> Option<VideoKind> {
    match raw {
        "clip" => Some(VideoKind::Clip),
        "loop" => Some(VideoKind::Loop),
        "generated" => Some(VideoKind::Generated),
        _ => None,
    }
}

pub fn video_order(order: &[VideoKind]) -> [VideoKind; 3] {
    let mut out = Vec::with_capacity(3);
    for &kind in order {
        if !out.contains(&kind) {
            out.push(kind);
        }
    }
    for kind in VideoKind::ALL {
        if !out.contains(&kind) {
            out.push(kind);
        }
    }
    [out[0], out[1], out[2]]
}

pub fn pick_video(
    videos: Option<&[TrackVideo]>,
    order: &[VideoKind],
    off: &[VideoKind],
    failed: &HashSet<VideoKind>,
    source: &SourceRule,
) -> Option<PickedVideo> {
    let videos = videos?;
    let rank = video_order(order);
    let mut usable: Vec<PickedVideo> = videos
        .iter()
        .filter_map(|video| {
            let kind = parse_kind(&video.kind)?;
            if off.contains(&kind) || failed.contains(&kind) {
                return None;
            }
            let url = source.check(&video.url).ok()?;
            Some(PickedVideo {
                kind,
                url: url.to_string(),
                offset_ms: video.offset_ms,
                r#loop: video.r#loop,
            })
        })
        .collect();
    usable.sort_by_key(|video| rank.iter().position(|k| *k == video.kind).unwrap_or(3));
    usable.into_iter().next()
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use sc_model::TrackVideo;
    use sc_settings::VideoKind;

    use super::{pick_video, video_order};
    use crate::source::SourceRule;

    fn item(kind: &str, name: &str, looped: bool) -> TrackVideo {
        TrackVideo {
            kind: kind.into(),
            url: format!("https://storage.scnative.dev/video/{name}.mp4"),
            offset_ms: 0,
            r#loop: looped,
        }
    }

    #[test]
    fn picks_by_order_skips_off_failed_and_invalid_urls() {
        let videos = vec![
            TrackVideo {
                kind: "clip".into(),
                url: "https://evil.example/video/bad.mp4".into(),
                offset_ms: 0,
                r#loop: false,
            },
            item("generated", "gen", true),
            item("loop", "lp", true),
            item("unknown", "x", false),
        ];
        let picked = pick_video(
            Some(&videos),
            &[VideoKind::Clip, VideoKind::Loop, VideoKind::Generated],
            &[],
            &HashSet::new(),
            &SourceRule::Storage,
        )
        .unwrap();
        assert_eq!(picked.kind, VideoKind::Loop);

        let picked = pick_video(
            Some(&videos),
            &[VideoKind::Generated],
            &[],
            &HashSet::new(),
            &SourceRule::Storage,
        )
        .unwrap();
        assert_eq!(picked.kind, VideoKind::Generated);

        let picked = pick_video(
            Some(&videos),
            &[VideoKind::Loop, VideoKind::Generated],
            &[VideoKind::Loop],
            &HashSet::new(),
            &SourceRule::Storage,
        )
        .unwrap();
        assert_eq!(picked.kind, VideoKind::Generated);

        let failed = HashSet::from([VideoKind::Generated]);
        assert!(
            pick_video(
                Some(&videos),
                &[VideoKind::Loop, VideoKind::Generated],
                &[VideoKind::Loop],
                &failed,
                &SourceRule::Storage,
            )
            .is_none()
        );
    }

    #[test]
    fn order_fills_missing_kinds_without_duplicates() {
        assert_eq!(
            video_order(&[VideoKind::Generated, VideoKind::Generated]),
            [VideoKind::Generated, VideoKind::Clip, VideoKind::Loop]
        );
    }
}

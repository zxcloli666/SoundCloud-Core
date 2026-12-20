use crate::common;

#[tokio::test]
async fn the_typescript_names_every_slice_method_and_type() {
    let (_dir, rig) = common::rig(common::Script::default()).await;
    let ts = rig.app.typescript();
    for name in [
        "lyrics.active",
        "lyrics.comments",
        "lyrics.find",
        "lyrics.notice",
        "lyrics.open",
        "lyrics.close",
        "lyrics.retry",
        "lyrics.align",
        "lyrics.follow",
        "lyrics.follow_comments",
        "lyrics.set_offset",
        "lyrics.step_offset",
        "lyrics.check",
        "lyrics.edit_text",
        "lyrics.paste",
        "lyrics.reset",
        "lyrics.find_open",
        "lyrics.find_type",
        "lyrics.find_retry",
        "lyrics.find_close",
        "lyrics.find_use",
        "LyricsEntry",
        "AlignStatus",
        "LyricsActive",
        "CommentsTimeline",
        "FindView",
        "LyricLine",
        "LyricsNotice",
        "OwnCheck",
    ] {
        assert!(ts.contains(name), "{name} is missing");
    }
    if let Ok(dir) = std::env::var("SC_TS_OUT") {
        let path = rig.app.write_typescript(dir.as_ref()).unwrap();
        println!("wrote {}", path.display());
    }
}

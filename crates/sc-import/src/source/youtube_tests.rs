use super::{YtRef, parse};
use crate::source::youtube_page::clock_ms;

#[test]
fn reads_video_and_playlist_links() {
    let list = "PLrAXtmErZgOeiKm4sgNOknGvNjby9efdf";
    assert_eq!(
        parse(&format!("https://www.youtube.com/playlist?list={list}")),
        Some(YtRef::Playlist(list.into()))
    );
    assert_eq!(
        parse(&format!("https://music.youtube.com/playlist?list={list}")),
        Some(YtRef::Playlist(list.into()))
    );
    assert_eq!(
        parse("https://youtu.be/dQw4w9WgXcQ?si=x"),
        Some(YtRef::Video("dQw4w9WgXcQ".into()))
    );
    assert_eq!(
        parse(&format!(
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ&list={list}"
        )),
        Some(YtRef::Video("dQw4w9WgXcQ".into()))
    );
    assert_eq!(
        parse("https://www.youtube.com/watch?v=dQw4w9WgXcQ&list=RDdQw4w9WgXcQ"),
        Some(YtRef::Video("dQw4w9WgXcQ".into()))
    );
    assert_eq!(parse("https://www.youtube.com/"), None);
    assert_eq!(parse("dQw4w9WgXcQ"), None);
}

#[test]
fn clock_text_becomes_milliseconds() {
    assert_eq!(clock_ms("3:35"), Some(215_000));
    assert_eq!(clock_ms("1:02:03"), Some(3_723_000));
    assert_eq!(clock_ms("live"), None);
}

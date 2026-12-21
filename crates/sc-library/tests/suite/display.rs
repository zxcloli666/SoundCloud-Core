use crate::common;

use common::{LIKES_FIRST, Script, encoded, loaded, ok, open, paged, rig, urn};
use serde_json::{Value, json};

fn custom_track(id: i64, title: &str, uploader: &str, enrichment: Option<Value>) -> Value {
    let mut track = json!({
        "id": id,
        "urn": urn(id),
        "title": title,
        "duration": 180_000,
        "artwork_url": null,
        "waveform_url": format!("https://wave.sndcdn.com/{id}_m.png"),
        "user": {
            "id": 100 + id,
            "urn": format!("soundcloud:users:{}", 100 + id),
            "username": uploader,
        },
    });
    if let Some(enrichment) = enrichment {
        track["enrichment"] = enrichment;
    }
    track
}

fn artist(id: &str, name: &str) -> Value {
    json!({
        "id": id,
        "name": name,
        "source": "mb",
        "confidence": 0.9,
        "verified": true,
    })
}

fn enriched(primary: (&str, &str), participants: Vec<Value>) -> Value {
    json!({
        "state": "done",
        "upload_kind": "original",
        "availability": "indexed",
        "primary_artist": artist(primary.0, primary.1),
        "participants": participants,
    })
}

fn participant(id: &str, name: &str, role: &str) -> Value {
    json!({ "artist": artist(id, name), "role": role, "confidence": 0.8 })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn published_tracks_carry_display_cleaned_fields_and_keep_raw_fields() {
    let tracks = vec![
        custom_track(1, "Song", "Uploader", None),
        custom_track(2, "Song", "  ", None),
        custom_track(
            3,
            "Song",
            "Uploader",
            Some(enriched(
                ("a1", "Main"),
                vec![
                    participant("a2", "Partner", "primary"),
                    participant("a3", "Guest", "featured"),
                ],
            )),
        ),
        custom_track(
            4,
            "МОКЕРИ, Psychosis - kill",
            "x",
            Some(enriched(("a1", "МОКЕРИ"), vec![])),
        ),
        custom_track(5, "Uploader - Song", "Uploader", None),
        custom_track(6, "Uploader, friends - subscribe", "Uploader", None),
        custom_track(7, "Someone - Song", "Uploader", None),
        custom_track(
            8,
            "Tyler, The Creator - Earfquake",
            "x",
            Some(enriched(("a1", "Tyler, The Creator"), vec![])),
        ),
        custom_track(
            9,
            "Song - Artist & Other",
            "x",
            Some(enriched(
                ("a1", "Artist"),
                vec![participant("a2", "Other", "primary")],
            )),
        ),
        custom_track(
            10,
            "Song - Artist (feat. Guest)",
            "x",
            Some(enriched(("a1", "Artist"), vec![])),
        ),
        custom_track(11, "Уннв-Без даты", "Уннв", None),
        custom_track(12, "x-ray", "Uploader", None),
        custom_track(13, "Song (Official Video)", "U", None),
        custom_track(14, "МОКЕРИ (moxckery)", "U", None),
        custom_track(15, "Uploader (feat. B) - Song (Remix)", "Uploader", None),
        custom_track(16, "Uploader — Song", "Uploader", None),
    ];

    let rig = rig(Script::default().on(LIKES_FIRST, [paged(tracks, false, Value::Null)])).await;
    rig.sign_in().await;
    open(&rig, json!({ "list": "likes" })).await;
    loaded(&rig, "likes", 16).await;

    type Case<'a> = (i64, &'a str, &'a str, &'a str, &'a [&'a str], bool);
    let cases: &[Case<'_>] = &[
        (1, "Song", "Song", "Uploader", &["Uploader"], false),
        (2, "Song", "Song", "", &[], false),
        (
            3,
            "Song",
            "Song",
            "Main, Partner, Guest",
            &["Main", "Partner", "Guest"],
            false,
        ),
        (
            4,
            "МОКЕРИ, Psychosis - kill",
            "kill",
            "МОКЕРИ, Psychosis",
            &["МОКЕРИ", "Psychosis"],
            true,
        ),
        (
            5,
            "Uploader - Song",
            "Song",
            "Uploader",
            &["Uploader"],
            true,
        ),
        (
            6,
            "Uploader, friends - subscribe",
            "Uploader, friends - subscribe",
            "Uploader",
            &["Uploader"],
            false,
        ),
        (
            7,
            "Someone - Song",
            "Someone - Song",
            "Uploader",
            &["Uploader"],
            false,
        ),
        (
            8,
            "Tyler, The Creator - Earfquake",
            "Earfquake",
            "Tyler, The Creator",
            &["Tyler, The Creator"],
            true,
        ),
        (
            9,
            "Song - Artist & Other",
            "Song",
            "Artist, Other",
            &["Artist", "Other"],
            true,
        ),
        (
            10,
            "Song - Artist (feat. Guest)",
            "Song",
            "Artist",
            &["Artist"],
            true,
        ),
        (11, "Уннв-Без даты", "Без даты", "Уннв", &["Уннв"], true),
        (12, "x-ray", "x-ray", "Uploader", &["Uploader"], false),
        (13, "Song (Official Video)", "Song", "U", &["U"], false),
        (14, "МОКЕРИ (moxckery)", "МОКЕРИ", "U", &["U"], false),
        (
            15,
            "Uploader (feat. B) - Song (Remix)",
            "Song (Remix)",
            "Uploader",
            &["Uploader"],
            true,
        ),
        (
            16,
            "Uploader — Song",
            "Song",
            "Uploader",
            &["Uploader"],
            true,
        ),
    ];

    for &(id, raw_title, clean_title, artist_line, names, split) in cases {
        let published = rig.track(&urn(id));
        assert_eq!(published["title"], raw_title, "raw title for {id}");
        assert_eq!(
            published["display"]["title"], clean_title,
            "display title for {id}"
        );
        assert_eq!(
            published["display"]["artist_line"], artist_line,
            "artistLine for {id}"
        );
        assert_eq!(
            published["display"]["artist_names"],
            json!(names),
            "artistNames for {id}"
        );
        assert_eq!(
            published["display"]["from_title_split"], split,
            "fromTitleSplit for {id}"
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn display_recomputes_when_enrichment_merges_or_title_is_edited() {
    let raw = custom_track(21, "МОКЕРИ, Psychosis - kill", "x", None);
    let with_enrichment = custom_track(
        21,
        "МОКЕРИ, Psychosis - kill",
        "x",
        Some(enriched(("a1", "МОКЕРИ"), vec![])),
    );
    let mut edited = with_enrichment.clone();
    edited["title"] = json!("МОКЕРИ - new song (Official Audio)");
    let track_path = format!("/tracks/{}", encoded(&urn(21)));
    let rig = rig(Script::default()
        .on(LIKES_FIRST, [paged(vec![raw], false, Value::Null)])
        .on(
            &format!("GET {track_path}"),
            [ok(&with_enrichment.to_string()), ok(&edited.to_string())],
        )
        .on(&format!("PUT {track_path}"), [ok("{}")]))
    .await;
    rig.sign_in().await;

    open(&rig, json!({ "list": "likes" })).await;
    loaded(&rig, "likes", 1).await;
    assert_eq!(
        rig.track(&urn(21))["display"]["title"],
        "МОКЕРИ, Psychosis - kill"
    );
    assert_eq!(rig.track(&urn(21))["display"]["artist_line"], "x");

    open(&rig, json!({ "list": "track", "urn": urn(21) })).await;
    loaded(&rig, &format!("track:{}", urn(21)), 1).await;
    assert_eq!(rig.track(&urn(21))["display"]["title"], "kill");
    assert_eq!(
        rig.track(&urn(21))["display"]["artist_line"],
        "МОКЕРИ, Psychosis"
    );
    assert_eq!(rig.track(&urn(21))["display"]["from_title_split"], true);

    rig.call(
        "library.track_details",
        json!({
            "urn": urn(21),
            "details": {
                "title": "МОКЕРИ - new song (Official Audio)",
                "description": "",
                "genre": "",
                "tags": [],
            },
        }),
    )
    .await;
    assert_eq!(
        rig.track(&urn(21))["title"],
        "МОКЕРИ - new song (Official Audio)"
    );
    assert_eq!(rig.track(&urn(21))["display"]["title"], "new song");
    assert_eq!(rig.track(&urn(21))["display"]["artist_line"], "МОКЕРИ");
}

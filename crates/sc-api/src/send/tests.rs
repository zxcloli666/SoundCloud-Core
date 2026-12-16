use super::codec::{LOGGED_BODY, decode, short, url_of};
use crate::call::Call;
use crate::error::ApiError;

#[test]
fn the_query_is_encoded_after_the_path() {
    let call = Call::get("/search").query("q", "a b&c").query("limit", 20);
    assert_eq!(
        url_of("https://api.scnative.dev", &call),
        "https://api.scnative.dev/search?q=a+b%26c&limit=20"
    );
    let more = Call::get("/tracks?ids=1").query("x", "y");
    assert_eq!(url_of("http://h", &more), "http://h/tracks?ids=1&x=y");
    assert_eq!(url_of("http://h", &Call::get("/me")), "http://h/me");
}

#[test]
fn bodies_decode_as_json_or_as_text() {
    let number: u32 = decode(b"42").unwrap();
    assert_eq!(number, 42);
    let text: String = decode(b"plain words").unwrap();
    assert_eq!(text, "plain words");
    let nothing: Option<u32> = decode(b"").unwrap();
    assert_eq!(nothing, None);
    let unit: () = decode(b"").unwrap();
    assert_eq!(unit, ());
    assert!(matches!(decode::<u32>(b"nope"), Err(ApiError::Decode(_))));
}

#[test]
fn logged_bodies_are_cut_on_a_char_boundary() {
    let long = "ж".repeat(400);
    let cut = short(&long);
    assert!(cut.len() <= LOGGED_BODY);
    assert!(long.starts_with(cut));
    assert_eq!(short("tiny"), "tiny");
}

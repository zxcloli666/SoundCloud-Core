use std::collections::HashMap;

use sc_rpc::{Router, RpcError};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Serialize, Deserialize, TS)]
struct Track {
    urn: String,
    title: String,
    plays: u64,
    artist: User,
}

#[derive(Serialize, Deserialize, TS)]
struct User {
    urn: String,
    name: String,
}

#[derive(Deserialize, TS)]
struct Lookup {
    urns: Vec<String>,
}

#[derive(Serialize, TS)]
struct Now {
    track: Option<Track>,
    tags: HashMap<String, String>,
}

async fn lookup(_: (), args: Lookup) -> Result<Vec<Track>, RpcError> {
    Ok(Vec::with_capacity(args.urns.len()))
}

async fn ping(_: (), _: ()) -> Result<(), RpcError> {
    Ok(())
}

fn router() -> Router<()> {
    let mut router = Router::new();
    router
        .method("tracks.lookup", lookup)
        .method("app.ping", ping)
        .slice::<Now>("player.now")
        .family::<Track>("track:")
        .event::<User>("chat.typing");
    router
}

#[test]
fn declares_every_reachable_type_once() {
    let ts = router().typescript();
    for name in [
        "Track",
        "User",
        "Lookup",
        "Now",
        "ServerMsg",
        "ClientMsg",
        "RpcError",
        "JsonValue",
    ] {
        let decl = format!("export type {name} =");
        assert_eq!(ts.matches(&decl).count(), 1, "{name} in\n{ts}");
    }
    assert!(ts.contains("plays: number"), "{ts}");
}

#[test]
fn maps_methods_slices_families_events() {
    let ts = router().typescript();
    assert!(
        ts.contains("\"app.ping\": { args: null, out: null };"),
        "{ts}"
    );
    assert!(
        ts.contains("\"tracks.lookup\": { args: Lookup, out: Array<Track> };"),
        "{ts}"
    );
    assert!(
        ts.contains("export type Slices = {\n  \"player.now\": Now;\n};"),
        "{ts}"
    );
    assert!(
        ts.contains("export type Families = {\n  \"track:\": Track;\n};"),
        "{ts}"
    );
    assert!(
        ts.contains("export type Events = {\n  \"chat.typing\": User;\n};"),
        "{ts}"
    );
}

#[test]
fn writes_rpc_ts() {
    let dir = std::env::temp_dir().join(format!("sc-rpc-ts-{}", std::process::id()));
    let path = router().write_typescript(&dir).unwrap();
    assert_eq!(path, dir.join("rpc.ts"));
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        router().typescript()
    );
    std::fs::remove_dir_all(dir).unwrap();
}

mod other {
    use serde::Serialize;
    use ts_rs::TS;

    #[derive(Serialize, TS)]
    pub struct User {
        pub id: u32,
    }
}

#[test]
#[should_panic(expected = "two different types export as User")]
fn name_clash_panics() {
    router().slice::<other::User>("chat.me");
}

#[test]
#[should_panic(expected = "registered twice")]
fn push_key_clash_panics() {
    router().event::<User>("player.now");
}

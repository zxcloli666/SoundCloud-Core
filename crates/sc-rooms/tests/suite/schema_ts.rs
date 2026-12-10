use crate::common;

use std::collections::HashSet;

use sc_rooms::clock::WallClock;

use common::server::RoomsServer;

#[tokio::test]
async fn typescript_schema_has_no_duplicate_type_names() {
    let server = RoomsServer::start().await;
    let rig = common::client(&server, "", WallClock::System).await;
    let ts = rig.app.typescript();

    let mut seen = HashSet::new();
    for line in ts.lines() {
        let Some(rest) = line.strip_prefix("export type ") else {
            continue;
        };
        let name = rest.split([' ', '<', '=']).next().unwrap();
        assert!(
            seen.insert(name.to_owned()),
            "duplicate TS type name emitted: {name}"
        );
    }

    for required in [
        "RoomState",
        "RoomSync",
        "RoomSyncStats",
        "RoomOpenList",
        "RoomChatState",
        "RoomNotice",
        "RoomError",
        "RoomCrossfade",
        "RoomImages",
        "RoomCover",
        "RoomBackdrop",
        "RoomBackdropStoredArg",
        "RoomBackdropReportArg",
        "ReportReason",
        "RoomPreview",
    ] {
        assert!(
            seen.contains(required),
            "missing expected TS type: {required}"
        );
    }

    for key in [
        "\"rooms.state\": RoomState;",
        "\"rooms.sync\": RoomSync;",
        "\"rooms.open\": RoomOpenList;",
        "\"rooms.chat\": RoomChatState;",
        "\"rooms.notice\": RoomNotice;",
        "\"rooms.create\":",
        "\"rooms.join\":",
        "\"rooms.join_open\":",
        "\"rooms.set_public\":",
        "\"rooms.set_crossfade\":",
        "\"rooms.sync_stats\":",
        "\"rooms.set_backdrop\":",
        "\"rooms.backdrop_pick\":",
        "\"rooms.backdrop_stored\":",
        "\"rooms.backdrop_stop\":",
        "\"rooms.backdrop_report\":",
    ] {
        assert!(ts.contains(key), "missing TS schema entry: {key}");
    }
    assert!(!ts.contains("syncBadge:"));
}

use sc_app::{App, Builder};

use crate::args::{
    RoomBackdropArgs, RoomBackdropReportArg, RoomBackdropStoredArg, RoomBoolArgs, RoomCoverArgs,
    RoomImagesArgs, RoomSlowModeArgs, RoomTitleArgs,
};
use crate::rpc::rpc_err;
use crate::state::Rooms;

pub(crate) fn register_settings(app: &mut Builder) {
    app.method("rooms.rename", |app: App, args: RoomTitleArgs| async move {
        let rooms = app.state::<Rooms>();
        rooms
            .rename(&args.title)
            .await
            .map_err(|err| rpc_err(rooms, err))
    })
    .method(
        "rooms.set_chat_enabled",
        |app: App, args: RoomBoolArgs| async move {
            let rooms = app.state::<Rooms>();
            rooms
                .set_chat_enabled(args.on)
                .await
                .map_err(|err| rpc_err(rooms, err))
        },
    )
    .method(
        "rooms.set_links",
        |app: App, args: RoomBoolArgs| async move {
            let rooms = app.state::<Rooms>();
            rooms
                .set_links(args.on)
                .await
                .map_err(|err| rpc_err(rooms, err))
        },
    )
    .method(
        "rooms.set_slow_mode",
        |app: App, args: RoomSlowModeArgs| async move {
            let rooms = app.state::<Rooms>();
            rooms
                .set_slow_mode(args.seconds)
                .await
                .map_err(|err| rpc_err(rooms, err))
        },
    )
    .method(
        "rooms.set_images",
        |app: App, args: RoomImagesArgs| async move {
            let rooms = app.state::<Rooms>();
            rooms
                .set_images(args.policy)
                .await
                .map_err(|err| rpc_err(rooms, err))
        },
    )
    .method(
        "rooms.set_cover",
        |app: App, args: RoomCoverArgs| async move {
            let rooms = app.state::<Rooms>();
            rooms
                .set_cover(args.cover)
                .await
                .map_err(|err| rpc_err(rooms, err))
        },
    )
    .method(
        "rooms.set_backdrop",
        |app: App, args: RoomBackdropArgs| async move {
            let rooms = app.state::<Rooms>();
            rooms
                .set_backdrop(args.preset)
                .await
                .map_err(|err| rpc_err(rooms, err))
        },
    )
    .method("rooms.backdrop_pick", |app: App, _: ()| async move {
        let rooms = app.state::<Rooms>();
        rooms
            .backdrop_pick()
            .await
            .map_err(|err| rpc_err(rooms, err))
    })
    .method(
        "rooms.backdrop_stored",
        |app: App, args: RoomBackdropStoredArg| async move {
            let rooms = app.state::<Rooms>();
            rooms
                .backdrop_stored(args.source, args.media_id)
                .await
                .map_err(|err| rpc_err(rooms, err))
        },
    )
    .method("rooms.backdrop_stop", |app: App, _: ()| async move {
        let rooms = app.state::<Rooms>();
        rooms
            .backdrop_stop()
            .await
            .map_err(|err| rpc_err(rooms, err))
    })
    .method(
        "rooms.backdrop_report",
        |app: App, args: RoomBackdropReportArg| async move {
            let rooms = app.state::<Rooms>();
            rooms
                .backdrop_report(args.media_id, args.reason, args.comment)
                .await
                .map_err(|err| rpc_err(rooms, err))
        },
    );
}

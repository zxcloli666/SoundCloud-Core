use sc_app::{App, Builder};
use sc_chat::{RoomModeration, RoomPreview};
use sc_rpc::RpcError;

use crate::args::{
    RoomBackdropArgs, RoomBoolArgs, RoomCodeArgs, RoomCoverArgs, RoomCreateArgs, RoomCrossfadeArgs,
    RoomImagesArgs, RoomJoinArgs, RoomJoinOpenArgs, RoomLinkCheckArgs, RoomMemberArgs,
    RoomModeratorArgs, RoomMuteArgs, RoomQueueArgs, RoomSlowModeArgs, RoomSuggestArgs,
    RoomTitleArgs, RoomVisibilityArgs, RoomWatchArgs,
};
use crate::state::Rooms;
use crate::text::error_text;
use crate::types::{RoomError, RoomLinkBlock, RoomOpenList, RoomState, RoomSyncStats};

type Done = Result<(), RpcError>;

pub(crate) fn register(app: &mut Builder) {
    register_lifecycle(app);
    register_moderation(app);
    register_settings(app);
}

fn register_lifecycle(app: &mut Builder) {
    app.method(
        "rooms.create",
        |app: App, args: RoomCreateArgs| async move {
            let rooms = app.state::<Rooms>();
            rooms
                .create(args.public, args.title)
                .await
                .map_err(|err| rpc_err(rooms, err))
        },
    )
    .method("rooms.join", |app: App, args: RoomJoinArgs| async move {
        let rooms = app.state::<Rooms>();
        rooms
            .join(&args.code)
            .await
            .map_err(|err| rpc_err(rooms, err))
    })
    .method(
        "rooms.join_open",
        |app: App, args: RoomJoinOpenArgs| async move {
            let rooms = app.state::<Rooms>();
            rooms
                .join_open(&args.host_id)
                .await
                .map_err(|err| rpc_err(rooms, err))
        },
    )
    .method("rooms.leave", |app: App, _: ()| async move {
        app.state::<Rooms>().leave().await;
        Done::Ok(())
    })
    .method("rooms.end", |app: App, _: ()| async move {
        app.state::<Rooms>().leave().await;
        Done::Ok(())
    })
    .method(
        "rooms.set_public",
        |app: App, args: RoomVisibilityArgs| async move {
            let rooms = app.state::<Rooms>();
            rooms
                .set_public(args.public)
                .await
                .map_err(|err| rpc_err(rooms, err))
        },
    )
    .method("rooms.open_list", |app: App, _: ()| async move {
        Ok::<RoomOpenList, RpcError>(app.state::<Rooms>().refresh_open().await)
    })
    .method(
        "rooms.open_watch",
        |app: App, args: RoomWatchArgs| async move {
            app.state::<Rooms>().set_open_watch(args.watching);
            Done::Ok(())
        },
    )
    .method("rooms.share_text", |app: App, _: ()| async move {
        Ok::<Option<String>, RpcError>(app.state::<Rooms>().current_share_text())
    })
    .method("rooms.clear_error", |app: App, _: ()| async move {
        app.state::<Rooms>().clear_error();
        Done::Ok(())
    })
    .method("rooms.sync_stats", |app: App, _: ()| async move {
        Ok::<RoomSyncStats, RpcError>(app.state::<Rooms>().sync_stats())
    })
    .method("rooms.chat_retry", |app: App, _: ()| async move {
        app.state::<Rooms>().retry_chat();
        Done::Ok(())
    })
    .method("rooms.chat_dismiss", |app: App, _: ()| async move {
        app.state::<Rooms>().dismiss_chat();
        Done::Ok(())
    })
    .method(
        "rooms.check_link",
        |app: App, args: RoomLinkCheckArgs| async move {
            Ok::<Option<RoomLinkBlock>, RpcError>(app.state::<Rooms>().check_link(&args.text))
        },
    )
    .method("rooms.preview", |app: App, args: RoomCodeArgs| async move {
        let rooms = app.state::<Rooms>();
        rooms
            .preview(&args.code)
            .await
            .map_err(|err| rpc_err(rooms, err))
    })
    .method(
        "rooms.set_crossfade",
        |app: App, args: RoomCrossfadeArgs| async move {
            let rooms = app.state::<Rooms>();
            rooms
                .0
                .settings
                .update(|settings| {
                    settings.room_crossfade = args.mode;
                    Ok(())
                })
                .map(|_| ())
                .map_err(|msg| RpcError::new("invalid", msg))
        },
    );
}

fn register_moderation(app: &mut Builder) {
    app.method("rooms.kick", |app: App, args: RoomMemberArgs| async move {
        let rooms = app.state::<Rooms>();
        rooms
            .moderate(RoomModeration::Kick {
                user_id: args.user_id,
            })
            .await
            .map_err(|err| rpc_err(rooms, err))
    })
    .method("rooms.ban", |app: App, args: RoomMemberArgs| async move {
        let rooms = app.state::<Rooms>();
        rooms
            .moderate(RoomModeration::Ban {
                user_id: args.user_id,
            })
            .await
            .map_err(|err| rpc_err(rooms, err))
    })
    .method("rooms.mute", |app: App, args: RoomMuteArgs| async move {
        let rooms = app.state::<Rooms>();
        rooms
            .moderate(RoomModeration::Mute {
                user_id: args.user_id,
                seconds: args.seconds,
            })
            .await
            .map_err(|err| rpc_err(rooms, err))
    })
    .method(
        "rooms.set_moderator",
        |app: App, args: RoomModeratorArgs| async move {
            let rooms = app.state::<Rooms>();
            rooms
                .moderate(RoomModeration::Moderator {
                    user_id: args.user_id,
                    on: args.on,
                })
                .await
                .map_err(|err| rpc_err(rooms, err))
        },
    )
    .method(
        "rooms.suggest",
        |app: App, args: RoomSuggestArgs| async move {
            let rooms = app.state::<Rooms>();
            rooms
                .suggest_track(args.track)
                .await
                .map_err(|err| rpc_err(rooms, err))
        },
    )
    .method(
        "rooms.queue_suggestion",
        |app: App, args: RoomQueueArgs| async move {
            let rooms = app.state::<Rooms>();
            rooms
                .queue_suggestion(&args.urn)
                .await
                .map_err(|err| rpc_err(rooms, err))
        },
    );
}

fn register_settings(app: &mut Builder) {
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
    );
}

fn rpc_err(rooms: &Rooms, err: RoomError) -> RpcError {
    let code = serde_json::to_value(err)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_else(|| "generic".to_owned());
    RpcError::new(code, error_text(rooms.lang(), err))
}

#[allow(dead_code)]
fn _ts_refs(_: RoomState, _: RoomPreview) {}

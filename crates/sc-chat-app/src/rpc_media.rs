use sc_app::{App, Builder};
use sc_rpc::{Raw, RpcError};

use crate::ATTACH_MAX_BYTES;
use crate::args::ChatConvArg;
use crate::args_media::{
    ChatBackdropArg, ChatBackdropReportArg, ChatBackdropStoredArg, ChatDropHoverArg, ChatHideArg,
    ChatHoldArg, ChatIdsArg, ChatMediaArg, ChatNotifyArg, ChatSelectArg, ChatStorageArg,
    ChatUploadArg,
};
use crate::attach::ChatAttached;
use crate::chat::Chat;
use crate::error::rpc_error;

type Done = Result<(), RpcError>;

pub(crate) fn register(app: &mut Builder) {
    register_attach(app);
    register_uploads(app);
    register_backdrop(app);
    register_storage(app);
    register_notify(app);
}

fn register_attach(app: &mut Builder) {
    app.method("chat.attach_pick", |app: App, args: ChatConvArg| async move {
        app.state::<Chat>().attach_pick(args.conv).await
    })
    .method_bytes(
        "chat.attach_data",
        ATTACH_MAX_BYTES,
        &["x-chat-conv", "x-chat-name"],
        |app: App, raw: Raw| async move {
            let conv = raw
                .header("x-chat-conv")
                .and_then(|conv| conv.parse().ok())
                .ok_or_else(|| RpcError::new("invalid", "x-chat-conv is missing"))?;
            let name = raw.header("x-chat-name").unwrap_or_default().to_owned();
            let attached: ChatAttached = app
                .state::<Chat>()
                .attach_data(conv, name, raw.body.to_vec())
                .await?;
            Ok(attached)
        },
    )
    .method("chat.attach_remove", |app: App, args: ChatMediaArg| async move {
        app.state::<Chat>().attach_remove(args.conv, args.id).await
    })
    .method("chat.album_cancel", |app: App, args: ChatConvArg| async move {
        app.state::<Chat>().album_cancel(args.conv).await
    })
    .method(
        "chat.attach_skipped_clear",
        |app: App, args: ChatConvArg| async move {
            app.state::<Chat>().attach_skipped_clear(args.conv);
            Done::Ok(())
        },
    )
    .method(
        "chat.drop_hover",
        |app: App, args: ChatDropHoverArg| async move {
            app.state::<Chat>().drop_hover_names(&args.names);
            Done::Ok(())
        },
    )
    .method("chat.drop_leave", |app: App, _: ()| async move {
        app.state::<Chat>().drag_leave();
        Done::Ok(())
    });
}

fn register_uploads(app: &mut Builder) {
    app.method(
        "chat.upload_cancel",
        |app: App, args: ChatUploadArg| async move {
            let uploads = app.state::<Chat>().0.media.uploads().clone();
            uploads.cancel(args.id).await.map_err(rpc_error)
        },
    )
    .method(
        "chat.upload_retry",
        |app: App, args: ChatUploadArg| async move {
            let uploads = app.state::<Chat>().0.media.uploads().clone();
            uploads.retry(args.id).await.map_err(rpc_error)?;
            uploads.states().retried(args.id);
            Done::Ok(())
        },
    )
    .method(
        "chat.upload_retry_many",
        |app: App, args: ChatIdsArg| async move {
            app.state::<Chat>().upload_retry_many(args.ids).await
        },
    )
    .method(
        "chat.media_retry",
        |app: App, args: ChatUploadArg| async move {
            app.state::<Chat>().media_retry(args.id);
            Done::Ok(())
        },
    )
    .method("chat.cache_size", |app: App, _: ()| async move {
        app.state::<Chat>().cache_size().await.map_err(rpc_error)
    })
    .method("chat.cache_clear", |app: App, _: ()| async move {
        app.state::<Chat>().cache_clear().await.map_err(rpc_error)
    })
    .method(
        "chat.gallery_open",
        |app: App, args: ChatConvArg| async move {
            app.state::<Chat>().gallery_open(args.conv).await;
            Done::Ok(())
        },
    )
    .method(
        "chat.gallery_more",
        |app: App, args: ChatConvArg| async move {
            app.state::<Chat>().gallery_more(args.conv).await;
            Done::Ok(())
        },
    )
    .method(
        "chat.gallery_close",
        |app: App, args: ChatConvArg| async move {
            app.state::<Chat>().gallery_close(args.conv);
            Done::Ok(())
        },
    )
    .method(
        "chat.embeds_open",
        |app: App, args: ChatConvArg| async move {
            app.state::<Chat>().embeds_open(args.conv).await;
            Done::Ok(())
        },
    )
    .method(
        "chat.embeds_more",
        |app: App, args: ChatConvArg| async move {
            app.state::<Chat>().embeds_more(args.conv).await;
            Done::Ok(())
        },
    )
    .method(
        "chat.embeds_close",
        |app: App, args: ChatConvArg| async move {
            app.state::<Chat>().embeds_close(args.conv);
            Done::Ok(())
        },
    );
}

fn register_backdrop(app: &mut Builder) {
    app.method("chat.avatar_pick", |app: App, args: ChatConvArg| async move {
        app.state::<Chat>().avatar_pick(args.conv).await
    })
    .method("chat.backdrop_pick", |app: App, args: ChatConvArg| async move {
        app.state::<Chat>().backdrop_pick(args.conv).await
    })
    .method("chat.backdrop_set", |app: App, args: ChatBackdropArg| async move {
        app.state::<Chat>()
            .backdrop_set(args.conv, args.key)
            .await
            .map_err(rpc_error)
    })
    .method(
        "chat.backdrop_stored",
        |app: App, args: ChatBackdropStoredArg| async move {
            app.state::<Chat>()
                .backdrop_stored(args.conv, args.source, args.media_id)
                .await
                .map_err(rpc_error)
        },
    )
    .method(
        "chat.backdrop_stop",
        |app: App, args: ChatConvArg| async move {
            app.state::<Chat>()
                .backdrop_stop(args.conv)
                .await
                .map_err(rpc_error)
        },
    )
    .method(
        "chat.backdrop_report",
        |app: App, args: ChatBackdropReportArg| async move {
            app.state::<Chat>()
                .backdrop_report(args.conv, args.media_id, args.reason, args.comment)
                .await
                .map_err(rpc_error)
        },
    )
    .method("chat.backdrop_hide", |app: App, args: ChatHideArg| async move {
        app.state::<Chat>().backdrop_hide(args.conv, args.hidden);
        Done::Ok(())
    });
}

fn register_storage(app: &mut Builder) {
    app.method("chat.storage_open", |app: App, args: ChatStorageArg| async move {
        app.state::<Chat>().storage_open(args.order, args.conv).await;
        Done::Ok(())
    })
    .method("chat.storage_more", |app: App, _: ()| async move {
        app.state::<Chat>().storage_more().await;
        Done::Ok(())
    })
    .method("chat.storage_close", |app: App, _: ()| async move {
        app.state::<Chat>().storage_close();
        Done::Ok(())
    })
    .method("chat.storage_usage", |app: App, _: ()| async move {
        app.state::<Chat>().storage_usage().await;
        Done::Ok(())
    })
    .method("chat.storage_select", |app: App, args: ChatSelectArg| async move {
        app.state::<Chat>().storage_select(args.ids, args.on);
        Done::Ok(())
    })
    .method("chat.storage_delete", |app: App, args: ChatIdsArg| async move {
        app.state::<Chat>().storage_delete(args.ids).await
    })
    .method("chat.storage_delete_all", |app: App, _: ()| async move {
        app.state::<Chat>().storage_delete_all().await
    })
    .method("chat.storage_dismiss_outcome", |app: App, _: ()| async move {
        app.state::<Chat>().storage_dismiss_outcome();
        Done::Ok(())
    })
    .method("chat.media_delete", |app: App, args: ChatIdsArg| async move {
        if args.ids.is_empty() {
            return Err(RpcError::new("invalid", "nothing to delete"));
        }
        app.state::<Chat>().storage_delete(args.ids).await
    })
    .method("chat.media_restore", |app: App, _: ()| async move {
        app.state::<Chat>().media_restore().await
    });
}

fn register_notify(app: &mut Builder) {
    app.method(
        "chat.notify_put",
        |app: App, args: ChatNotifyArg| async move {
            app.state::<Chat>().put_notify(args.prefs);
            Done::Ok(())
        },
    )
    .method(
        "chat.toast_dismiss",
        |app: App, args: ChatConvArg| async move {
            app.state::<Chat>().dismiss_toast(args.conv);
            Done::Ok(())
        },
    )
    .method(
        "chat.toast_hold",
        |app: App, args: ChatHoldArg| async move {
            app.state::<Chat>().hold_toast(args.conv, args.held);
            Done::Ok(())
        },
    );
}

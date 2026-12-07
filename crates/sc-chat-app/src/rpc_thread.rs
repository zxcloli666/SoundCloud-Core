use sc_app::{App, Builder};
use sc_rpc::RpcError;

use crate::args::ChatConvArg;
use crate::args_thread::{
    ChatAttachEmbedArg, ChatDeleteArg, ChatDismissLinkArg, ChatForwardArg, ChatMessageArg,
    ChatPickArg, ChatPinArg, ChatReactArg, ChatRemoveEmbedArg, ChatSeqArg, ChatShareEmbedArg,
    ChatTailArg, ChatTargetArg, ChatTextArg, ChatTtlArg,
};
use crate::chat::Chat;
use crate::error::rpc_error;

type Done = Result<(), RpcError>;

pub(crate) fn register(app: &mut Builder) {
    register_thread(app);
    register_compose(app);
    register_message(app);
}

fn register_thread(app: &mut Builder) {
    app.method("chat.open", |app: App, args: ChatConvArg| async move {
        app.state::<Chat>().open_thread(args.conv).await
    })
    .method("chat.close", |app: App, args: ChatConvArg| async move {
        app.state::<Chat>().close_thread(args.conv).await;
        Done::Ok(())
    })
    .method("chat.load_before", |app: App, args: ChatConvArg| async move {
        app.state::<Chat>().load_before(args.conv).await
    })
    .method("chat.load_after", |app: App, args: ChatConvArg| async move {
        app.state::<Chat>().load_after(args.conv).await
    })
    .method("chat.jump", |app: App, args: ChatSeqArg| async move {
        app.state::<Chat>().jump(args.conv, args.seq).await
    })
    .method("chat.seen", |app: App, args: ChatSeqArg| async move {
        app.state::<Chat>().seen(args.conv, args.seq).await;
        Done::Ok(())
    })
    .method("chat.tail", |app: App, args: ChatTailArg| async move {
        app.state::<Chat>().set_tail(args.conv, args.at_bottom);
        Done::Ok(())
    })
    .method("chat.set_ttl", |app: App, args: ChatTtlArg| async move {
        let chat = app.state::<Chat>();
        let summary = chat
            .0
            .runtime
            .set_ttl(args.conv, args.ttl)
            .await
            .map_err(rpc_error)?;
        chat.summary_changed(summary);
        Done::Ok(())
    });
}

fn register_compose(app: &mut Builder) {
    app.method("chat.compose_text", |app: App, args: ChatTextArg| async move {
        app.state::<Chat>()
            .compose_text(args.conv, args.text, args.caret)
    })
    .method("chat.compose_reply", |app: App, args: ChatTargetArg| async move {
        app.state::<Chat>().compose_reply(args.conv, args.client_id)
    })
    .method("chat.compose_edit", |app: App, args: ChatTargetArg| async move {
        app.state::<Chat>()
            .compose_edit(args.conv, args.client_id)
            .await
    })
    .method("chat.compose_edit_last", |app: App, args: ChatConvArg| async move {
        app.state::<Chat>().compose_edit_last(args.conv).await
    })
    .method(
        "chat.compose_pick_mention",
        |app: App, args: ChatPickArg| async move {
            app.state::<Chat>()
                .compose_pick_mention(args.conv, args.user_id)
        },
    )
    .method("chat.compose_send", |app: App, args: ChatConvArg| async move {
        app.state::<Chat>().compose_send(args.conv).await
    })
    .method(
        "chat.compose_attach_embed",
        |app: App, args: ChatAttachEmbedArg| async move {
            app.state::<Chat>()
                .compose_attach_embed(args.conv, args.embed)
        },
    )
    .method(
        "chat.compose_remove_embed",
        |app: App, args: ChatRemoveEmbedArg| async move {
            app.state::<Chat>()
                .compose_remove_embed(args.conv, args.urn)
        },
    )
    .method(
        "chat.compose_dismiss_link",
        |app: App, args: ChatDismissLinkArg| async move {
            app.state::<Chat>()
                .compose_dismiss_link(args.conv, args.url)
        },
    )
    .method(
        "chat.share_embed",
        |app: App, args: ChatShareEmbedArg| async move {
            app.state::<Chat>()
                .share_embed(args.convs, args.embed, args.comment)
                .await
        },
    )
    .method("chat.forward", |app: App, args: ChatForwardArg| async move {
        app.state::<Chat>()
            .forward(args.from, args.client_ids, args.to)
            .await
    });
}

fn register_message(app: &mut Builder) {
    app.method("chat.react", |app: App, args: ChatReactArg| async move {
        app.state::<Chat>()
            .react(args.conv, args.client_id, args.emoji)
            .await
    })
    .method("chat.pin", |app: App, args: ChatPinArg| async move {
        app.state::<Chat>()
            .pin(args.conv, args.client_id, args.pinned)
            .await
    })
    .method("chat.delete", |app: App, args: ChatDeleteArg| async move {
        app.state::<Chat>()
            .delete(args.conv, args.client_ids, args.for_all)
            .await
    })
    .method("chat.retry", |app: App, args: ChatMessageArg| async move {
        app.state::<Chat>().retry(args.conv, args.client_id).await
    })
    .method(
        "chat.actions",
        |app: App, args: ChatMessageArg| async move {
            app.state::<Chat>().actions(args.conv, args.client_id)
        },
    );
}

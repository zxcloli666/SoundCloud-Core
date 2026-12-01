use sc_app::{App, Builder};
use sc_chat::{ChatPhase, ConvId, ConversationPatch, CreateConversation, MyPatch};
use sc_link::{Link, LoginStart};
use sc_rpc::RpcError;

use crate::args::{
    ChatConvArg, ChatFilterArg, ChatMuteArg, ChatRemoveArg, ChatResetArg, ChatShowArg,
    ChatUpdateArg,
};
use crate::chat::Chat;
use crate::error::rpc_error;

type Done = Result<(), RpcError>;

pub(crate) fn register(app: &mut Builder) {
    register_life(app);
    register_login(app);
    register_list(app);
    register_changes(app);
    crate::rpc_thread::register(app);
    crate::rpc_social::register(app);
    crate::rpc_media::register(app);
}

fn register_life(app: &mut Builder) {
    app.method("chat.retry_keychain", |app: App, _: ()| async move {
        app.state::<Chat>().0.runtime.retry_keychain();
        Done::Ok(())
    })
    .method("chat.reset_keys", |app: App, args: ChatResetArg| async move {
        app.state::<Chat>().reset_keys(args.plan).await
    })
    .method("chat.logout", |app: App, _: ()| async move {
        let login = app.state::<Link>().login();
        if login.view().sealed {
            login.cancel();
        }
        app.state::<Chat>().logout().await
    })
    .method("chat.show", |app: App, args: ChatShowArg| async move {
        app.state::<Chat>().show(args.nav);
        Done::Ok(())
    });
}

fn register_login(app: &mut Builder) {
    app.method("chat.login_begin", |app: App, _: ()| async move {
        let chat = app.state::<Chat>();
        if chat.0.status.borrow().chat.phase == ChatPhase::BoundOther {
            chat.0.runtime.log_out().await.map_err(rpc_error)?;
        }
        app.state::<Link>().login().start(LoginStart {
            plain: false,
            sealed_only: true,
        });
        Done::Ok(())
    })
    .method("chat.login_cancel", |app: App, _: ()| async move {
        app.state::<Link>().login().cancel();
        Done::Ok(())
    });
}

fn register_list(app: &mut Builder) {
    app.method(
        "chat.set_filter",
        |app: App, args: ChatFilterArg| async move {
            app.state::<Chat>().set_filter(args.filter);
            Done::Ok(())
        },
    )
    .method("chat.list_more", |app: App, _: ()| async move {
        app.state::<Chat>().list_more();
        Done::Ok(())
    })
    .method(
        "chat.create",
        |app: App, args: CreateConversation| async move {
            let chat = app.state::<Chat>();
            let created = chat.0.runtime.create(args).await.map_err(rpc_error)?;
            chat.0.refresh.notify_one();
            Result::<ConvId, RpcError>::Ok(created.id)
        },
    )
    .method("chat.accept", |app: App, args: ChatConvArg| async move {
        let chat = app.state::<Chat>();
        chat.0.runtime.accept(args.conv).await.map_err(rpc_error)?;
        chat.0.refresh.notify_one();
        Done::Ok(())
    })
    .method("chat.decline", |app: App, args: ChatConvArg| async move {
        let chat = app.state::<Chat>();
        chat.0.runtime.decline(args.conv).await.map_err(rpc_error)?;
        chat.0.refresh.notify_one();
        Done::Ok(())
    });
}

fn register_changes(app: &mut Builder) {
    app.method("chat.update", |app: App, args: ChatUpdateArg| async move {
        let chat = app.state::<Chat>();
        chat.0
            .runtime
            .update(args.conv, args.patch)
            .await
            .map_err(rpc_error)?;
        chat.0.refresh.notify_one();
        Done::Ok(())
    })
    .method("chat.remove", |app: App, args: ChatRemoveArg| async move {
        let chat = app.state::<Chat>();
        chat.0
            .runtime
            .delete_conversation(args.conv, args.scope)
            .await
            .map_err(rpc_error)?;
        chat.0.refresh.notify_one();
        Done::Ok(())
    })
    .method("chat.mute", |app: App, args: ChatMuteArg| async move {
        let chat = app.state::<Chat>();
        let patch = ConversationPatch {
            me: Some(MyPatch {
                mute: Some(args.until),
                notify: None,
                pinned: None,
                archived: None,
            }),
            ..ConversationPatch::default()
        };
        chat.0
            .runtime
            .update(args.conv, patch)
            .await
            .map_err(rpc_error)?;
        chat.0.refresh.notify_one();
        Done::Ok(())
    });
}

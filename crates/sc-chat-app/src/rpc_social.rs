use sc_app::{App, Builder};
use sc_chat::{ConvId, ReportInput};
use sc_rpc::RpcError;

use crate::args::ChatConvArg;
use crate::args_thread::{
    ChatAlertArg, ChatDeviceArg, ChatInviteArg, ChatInviteTokenArg, ChatJoinArg, ChatLogArg,
    ChatMemberArg, ChatMembersArg, ChatModerateArg, ChatRoleArg, ChatSearchArg, ChatSettingsArg,
    ChatUserArg,
};
use crate::chat::Chat;
use crate::devices::DeviceAction;
use crate::error::rpc_error;

type Done = Result<(), RpcError>;

pub(crate) fn register(app: &mut Builder) {
    register_search(app);
    register_members(app);
    register_safety(app);
    register_devices(app);
    register_public(app);
}

fn register_search(app: &mut Builder) {
    app.method("chat.search", |app: App, args: ChatSearchArg| async move {
        app.state::<Chat>().search(args.query, args.conv);
        Done::Ok(())
    })
    .method("chat.search_more", |app: App, _: ()| async move {
        app.state::<Chat>().search_more().await;
        Done::Ok(())
    });
}

fn register_members(app: &mut Builder) {
    app.method(
        "chat.member_add",
        |app: App, args: ChatMembersArg| async move {
            let chat = app.state::<Chat>();
            chat.member_add(args.conv, args.users)
                .await
                .map_err(rpc_error)
        },
    )
    .method(
        "chat.member_remove",
        |app: App, args: ChatMemberArg| async move {
            let chat = app.state::<Chat>();
            chat.member_remove(args.conv, args.user_id)
                .await
                .map_err(rpc_error)
        },
    )
    .method(
        "chat.member_role",
        |app: App, args: ChatRoleArg| async move {
            let chat = app.state::<Chat>();
            chat.member_role(args.conv, args.user_id, args.role)
                .await
                .map_err(rpc_error)
        },
    )
    .method(
        "chat.invite_create",
        |app: App, args: ChatInviteArg| async move {
            let chat = app.state::<Chat>();
            chat.invite_create(args.conv, args.options)
                .await
                .map_err(rpc_error)
        },
    )
    .method(
        "chat.invite_revoke",
        |app: App, args: ChatInviteTokenArg| async move {
            let chat = app.state::<Chat>();
            chat.invite_revoke(args.conv, args.token)
                .await
                .map_err(rpc_error)
        },
    )
    .method(
        "chat.invite_join",
        |app: App, args: ChatJoinArg| async move {
            let chat = app.state::<Chat>();
            let joined = chat
                .0
                .runtime
                .invite_join(&args.token)
                .await
                .map_err(rpc_error)?;
            chat.0.refresh.notify_one();
            Result::<ConvId, RpcError>::Ok(joined.id)
        },
    )
    .method("chat.user_card", |app: App, args: ChatUserArg| async move {
        let card = app.state::<Chat>().user_card(&args.user_id).await;
        card.map_err(rpc_error)
    });
}

fn register_safety(app: &mut Builder) {
    app.method("chat.block", |app: App, args: ChatUserArg| async move {
        app.state::<Chat>()
            .block(args.user_id)
            .await
            .map_err(rpc_error)
    })
    .method("chat.unblock", |app: App, args: ChatUserArg| async move {
        app.state::<Chat>()
            .unblock(args.user_id)
            .await
            .map_err(rpc_error)
    })
    .method("chat.report", |app: App, args: ReportInput| async move {
        app.state::<Chat>().report(args).await.map_err(rpc_error)
    })
    .method(
        "chat.settings_put",
        |app: App, args: ChatSettingsArg| async move {
            let settings = app.state::<Chat>().put_settings(args.patch).await;
            settings.map_err(rpc_error)
        },
    );
}

fn register_devices(app: &mut Builder) {
    let actions = [
        ("chat.device_confirm", DeviceAction::Confirm),
        ("chat.device_not_me", DeviceAction::NotMe),
        ("chat.device_remove", DeviceAction::Remove),
    ];
    for (name, action) in actions {
        app.method(name, move |app: App, args: ChatDeviceArg| async move {
            app.state::<Chat>()
                .device_action(args.id, action)
                .await
                .map_err(rpc_error)
        });
    }
    app.method("chat.devices_refresh", |app: App, _: ()| async move {
        app.state::<Chat>().load_devices().await.map_err(rpc_error)
    })
    .method(
        "chat.device_alerts_seen",
        |app: App, args: ChatAlertArg| async move {
            app.state::<Chat>().alert_seen(args.id, args.later);
            Done::Ok(())
        },
    );
}

fn register_public(app: &mut Builder) {
    app.method("chat.public_open", |app: App, _: ()| async move {
        app.state::<Chat>().public_open().await
    })
    .method(
        "chat.public_moderate",
        |app: App, args: ChatModerateArg| async move {
            app.state::<Chat>()
                .public_moderate(args.user_id, args.action)
                .await
                .map_err(rpc_error)
        },
    )
    .method("chat.public_log", |app: App, args: ChatLogArg| async move {
        let log = app
            .state::<Chat>()
            .0
            .runtime
            .public_log(args.before, None)
            .await;
        log.map_err(rpc_error)
    })
    .method(
        "chat.public_people",
        |app: App, args: ChatConvArg| async move {
            let chat = app.state::<Chat>();
            chat.load_members(args.conv).await;
            chat.know_people(args.conv).await;
            Done::Ok(())
        },
    );
}

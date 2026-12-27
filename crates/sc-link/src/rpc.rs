use sc_app::{App, Builder};
use sc_rpc::RpcError;
use serde::Deserialize;
use ts_rs::TS;

use crate::intent::LinkIntent;
use crate::link::Link;
use crate::login::LoginStart;
use crate::provider::{
    CompleteMergeArgs, EnabledProvidersView, ResolveConflictArgs, StartProviderArgs,
};
use crate::qr::QrMode;

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct QrStart {
    pub mode: QrMode,
    #[serde(default)]
    pub plain: bool,
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct LinkText {
    pub text: String,
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct UqChoice {
    pub opt_in: bool,
}

pub(crate) fn register(app: &mut Builder) {
    app.method("login.start", |app: App, args: LoginStart| async move {
        app.state::<Link>().login().start(args);
        Ok(())
    })
    .method("login.retry", |app: App, _: ()| async move {
        app.state::<Link>().login().retry();
        Ok(())
    })
    .method("login.reopen", |app: App, _: ()| async move {
        app.state::<Link>().login().reopen();
        Ok(())
    })
    .method("login.cancel", |app: App, _: ()| async move {
        app.state::<Link>().login().cancel();
        Ok(())
    })
    .method("login.providers_refresh", |app: App, _: ()| async move {
        Ok::<EnabledProvidersView, RpcError>(app.state::<Link>().provider().refresh_enabled().await)
    })
    .method(
        "login.start_provider",
        |app: App, args: StartProviderArgs| async move {
            app.state::<Link>().provider().start(args);
            Ok(())
        },
    )
    .method("login.provider_reopen", |app: App, _: ()| async move {
        app.state::<Link>().provider().reopen();
        Ok(())
    })
    .method("login.provider_cancel", |app: App, _: ()| async move {
        app.state::<Link>().provider().cancel();
        Ok(())
    })
    .method("link.connect_soundcloud", |app: App, _: ()| async move {
        app.state::<Link>().provider().connect_soundcloud();
        Ok(())
    })
    .method(
        "link.complete_soundcloud_merge",
        |app: App, args: CompleteMergeArgs| async move {
            app.state::<Link>()
                .provider()
                .complete_soundcloud_merge(args)
                .await
        },
    )
    .method(
        "link.resolve_provider_conflict",
        |app: App, args: ResolveConflictArgs| async move {
            app.state::<Link>()
                .provider()
                .resolve_provider_conflict(args)
                .await
        },
    );
    app.method("link.qr_start", |app: App, args: QrStart| async move {
        app.state::<Link>().qr().start(args.mode, args.plain);
        Ok(())
    })
    .method("link.qr_stop", |app: App, _: ()| async move {
        app.state::<Link>().qr().stop();
        Ok(())
    })
    .method("link.approve_scan", |app: App, args: LinkText| async move {
        app.state::<Link>().approve().scan(&args.text);
        Ok(())
    })
    .method("link.approve_confirm", |app: App, _: ()| async move {
        app.state::<Link>().approve().confirm().await;
        Ok(())
    })
    .method("link.approve_cancel", |app: App, _: ()| async move {
        app.state::<Link>().approve().cancel();
        Ok(())
    });
    app.method("link.phone_start", |app: App, _: ()| async move {
        app.state::<Link>().phone().start().await;
        Ok(())
    })
    .method("link.phone_open", |app: App, _: ()| async move {
        app.state::<Link>().phone().open_dialog().await;
        Ok(())
    })
    .method("link.phone_close", |app: App, _: ()| async move {
        app.state::<Link>().phone().close_dialog();
        Ok(())
    })
    .method("link.phone_reopen", |app: App, _: ()| async move {
        app.state::<Link>().phone().reopen();
        Ok(())
    })
    .method("link.phone_paste", |app: App, args: LinkText| async move {
        app.state::<Link>().phone().paste(&args.text).await;
        Ok(())
    })
    .method(
        "link.phone_clear_paste_error",
        |app: App, _: ()| async move {
            app.state::<Link>().phone().clear_paste_error();
            Ok(())
        },
    );
    app.method("link.mobile_refresh", |app: App, _: ()| async move {
        app.state::<Link>().mobile().refresh(false).await;
        Ok(())
    })
    .method("link.mobile_unlink", |app: App, _: ()| async move {
        app.state::<Link>().mobile().unlink().await;
        Ok(())
    })
    .method(
        "link.mobile_set_uq",
        |app: App, args: UqChoice| async move {
            app.state::<Link>().mobile().set_uq(args.opt_in).await;
            Ok(())
        },
    );
    app.method("link.incoming", |app: App, args: LinkText| async move {
        app.state::<Link>()
            .incoming(&args.text)
            .map_err(|error| RpcError::new("invalid_link", error.to_string()))
    })
    .method("link.take_pending", |app: App, _: ()| async move {
        Ok::<Option<LinkIntent>, RpcError>(app.state::<Link>().take_pending())
    });
}

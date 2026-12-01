use sc_app::{App, Builder};

use crate::rpc_args::{PayAuraArgs, PayHexArgs, PayIdArgs, PayKeyArgs, PayMinutesArgs, PayUrnArgs};
use crate::state::Pay;

pub(crate) fn register(app: &mut Builder) {
    app.method(
        "pay.offer_dismiss",
        |app: App, args: PayIdArgs| async move {
            app.state::<Pay>().offer_dismiss(&args.id).await;
            Ok(())
        },
    )
    .method("pay.offer_take", |app: App, args: PayIdArgs| async move {
        app.state::<Pay>().offer_take(&args.id).await;
        Ok(())
    })
    .method("pay.refresh_offer", |app: App, _: ()| async move {
        app.state::<Pay>().refresh_offer().await;
        Ok(())
    })
    .method(
        "pay.moment_dismiss",
        |app: App, args: PayKeyArgs| async move {
            app.state::<Pay>().moment_dismiss(&args.key);
            Ok(())
        },
    )
    .method(
        "pay.set_tz_offset",
        |app: App, args: PayMinutesArgs| async move {
            app.state::<Pay>().set_tz_offset(args.minutes);
            Ok(())
        },
    )
    .method("pay.discord_open", |app: App, _: ()| async move {
        app.state::<Pay>().discord_open()
    })
    .method(
        "pay.profile_load",
        |app: App, args: PayUrnArgs| async move {
            app.state::<Pay>().profile_load(&args.urn).await;
            Ok(())
        },
    )
    .method("pay.artist_load", |app: App, args: PayIdArgs| async move {
        app.state::<Pay>().artist_load(&args.id).await;
        Ok(())
    })
    .method("pay.aura_pick", |app: App, args: PayAuraArgs| async move {
        app.state::<Pay>().aura_pick(args.id)
    })
    .method(
        "pay.aura_pick_custom",
        |app: App, args: PayHexArgs| async move { app.state::<Pay>().aura_pick_custom(&args.hex) },
    )
    .method(
        "pay.set_viewer_accent",
        |app: App, args: PayHexArgs| async move {
            app.state::<Pay>().set_viewer_accent(&args.hex);
            Ok(())
        },
    );
}

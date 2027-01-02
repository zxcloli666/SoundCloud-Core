use sc_app::{App, Builder};

use crate::rpc_args::{
    PayAskTrialArgs, PayCardRetryArgs, PayCardSubmitArgs, PayCodeArgs, PayContinueArgs,
    PayLinkStartArgs, PayMethodArgs, PayOpenArgs, PayPlanArgs, PayRawInputArgs, PayRecipientArgs,
    PayRedeemSubmitArgs, PayRefBonusArgs, PayRenewArgs, PaySharedMemberArgs, PaySharedPreviewArgs,
    PayShopCheckoutArgs, PayStepArgs, PayTierArgs, PayUrlArgs,
};
use crate::state::Pay;

pub(crate) fn register(app: &mut Builder) {
    app.method("pay.open", |app: App, args: PayOpenArgs| async move {
        app.state::<Pay>()
            .open_page(args.intent, args.plan, args.offer_id)
            .await;
        Ok(())
    })
    .method("pay.close", |app: App, _: ()| async move {
        app.state::<Pay>().close_page().await;
        Ok(())
    })
    .method("pay.set_step", |app: App, args: PayStepArgs| async move {
        app.state::<Pay>().set_step(args.step);
        Ok(())
    })
    .method("pay.back", |app: App, _: ()| async move {
        app.state::<Pay>().go_back().await;
        Ok(())
    })
    .method("pay.set_tier", |app: App, args: PayTierArgs| async move {
        app.state::<Pay>().set_tier(args.tier);
        Ok(())
    })
    .method(
        "pay.set_recipient",
        |app: App, args: PayRecipientArgs| async move {
            app.state::<Pay>().set_recipient(args.recipient);
            Ok(())
        },
    )
    .method("pay.pick_plan", |app: App, args: PayPlanArgs| async move {
        app.state::<Pay>().pick_plan(args.plan_id);
        Ok(())
    })
    .method(
        "pay.pick_method",
        |app: App, args: PayMethodArgs| async move {
            app.state::<Pay>().pick_method(args.method_id);
            Ok(())
        },
    )
    .method("pay.set_renew", |app: App, args: PayRenewArgs| async move {
        app.state::<Pay>().set_renew(args.renew);
        Ok(())
    })
    .method(
        "pay.pick_trial_method",
        |app: App, args: PayMethodArgs| async move {
            app.state::<Pay>().pick_trial_method(args.method_id);
            Ok(())
        },
    )
    .method(
        "pay.ask_trial",
        |app: App, args: PayAskTrialArgs| async move {
            app.state::<Pay>().set_ask_trial(args.ask);
            Ok(())
        },
    )
    .method(
        "pay.set_ref_bonus",
        |app: App, args: PayRefBonusArgs| async move {
            app.state::<Pay>().set_ref_bonus(args.bonus);
            Ok(())
        },
    )
    .method("pay.check_ref", |app: App, args: PayCodeArgs| async move {
        app.state::<Pay>().check_ref(&args.code).await;
        Ok(())
    })
    .method("pay.refresh_plans", |app: App, _: ()| async move {
        app.state::<Pay>().refresh_plans().await;
        Ok(())
    })
    .method("pay.refresh_subscription", |app: App, _: ()| async move {
        app.state::<Pay>().refresh_subscription().await;
        Ok(())
    })
    .method("pay.refresh_binds", |app: App, _: ()| async move {
        app.state::<Pay>().refresh_binds().await;
        Ok(())
    })
    .method("pay.refresh_shared", |app: App, _: ()| async move {
        app.state::<Pay>().refresh_shared().await;
        Ok(())
    })
    .method("pay.refresh_gifts", |app: App, _: ()| async move {
        app.state::<Pay>().refresh_gifts().await;
        Ok(())
    })
    .method("pay.refresh_referral", |app: App, _: ()| async move {
        app.state::<Pay>().refresh_referral().await;
        Ok(())
    })
    .method("pay.checkout", |app: App, _: ()| async move {
        app.state::<Pay>().checkout().await;
        Ok(())
    })
    .method(
        "pay.shop_checkout",
        |app: App, args: PayShopCheckoutArgs| async move {
            app.state::<Pay>()
                .shop_checkout(args.product_kind, args.product_ref, args.method)
                .await;
            Ok(())
        },
    )
    .method("pay.checkout_once", |app: App, _: ()| async move {
        app.state::<Pay>().checkout_once().await;
        Ok(())
    })
    .method("pay.checkout_retry", |app: App, _: ()| async move {
        app.state::<Pay>().checkout_retry().await;
        Ok(())
    })
    .method("pay.checkout_cancel", |app: App, _: ()| async move {
        app.state::<Pay>().checkout_cancel().await;
        Ok(())
    })
    .method(
        "pay.trial_checkout",
        |app: App, args: PayMethodArgs| async move {
            app.state::<Pay>().trial_checkout(args.method_id).await;
            Ok(())
        },
    )
    .method("pay.order_refresh_qr", |app: App, _: ()| async move {
        app.state::<Pay>().refresh_order_qr().await;
        Ok(())
    })
    .method("pay.fallback", |app: App, _: ()| async move {
        app.state::<Pay>().fallback_order().await;
        Ok(())
    })
    .method("pay.confirm_renewal", |app: App, _: ()| async move {
        app.state::<Pay>().confirm_renewal().await;
        Ok(())
    })
    .method("pay.confirm_reopen", |app: App, _: ()| async move {
        app.state::<Pay>().confirm_reopen().await;
        Ok(())
    })
    .method(
        "pay.open_checkout_url",
        |app: App, args: PayUrlArgs| async move { app.state::<Pay>().open_checkout_url(&args.url) },
    )
    .method("pay.open_boosty", |app: App, _: ()| async move {
        app.state::<Pay>().open_boosty()
    })
    .method(
        "pay.card_link_start",
        |app: App, args: PayLinkStartArgs| async move {
            app.state::<Pay>()
                .start_card_link(args.method, args.trial, args.for_checkout)
                .await;
            Ok(())
        },
    )
    .method(
        "pay.card_link_submit",
        |app: App, args: PayCardSubmitArgs| async move {
            app.state::<Pay>().submit_card(args.into_card()).await;
            Ok(())
        },
    )
    .method(
        "pay.card_link_retry",
        |app: App, args: PayCardRetryArgs| async move {
            app.state::<Pay>().retry_card_link(args.mode).await;
            Ok(())
        },
    )
    .method("pay.card_link_cancel", |app: App, _: ()| async move {
        app.state::<Pay>().cancel_card_link().await;
        Ok(())
    })
    .method(
        "pay.sbp_link_start",
        |app: App, args: PayLinkStartArgs| async move {
            app.state::<Pay>()
                .start_sbp_link(args.method, args.trial, args.for_checkout)
                .await;
            Ok(())
        },
    )
    .method("pay.sbp_link_relink", |app: App, _: ()| async move {
        app.state::<Pay>().relink_sbp().await;
        Ok(())
    })
    .method("pay.sbp_link_cancel", |app: App, _: ()| async move {
        app.state::<Pay>().cancel_sbp_link().await;
        Ok(())
    })
    .method(
        "pay.bind_remove",
        |app: App, args: PayMethodArgs| async move {
            app.state::<Pay>().remove_bind(args.method_id).await;
            Ok(())
        },
    )
    .method(
        "pay.cancel_subscription",
        |app: App, args: PayMethodArgs| async move {
            app.state::<Pay>().cancel_subscription(args.method_id).await;
            Ok(())
        },
    )
    .method(
        "pay.continue_subscription",
        |app: App, args: PayContinueArgs| async move {
            app.state::<Pay>()
                .continue_subscription(args.method_id)
                .await;
            Ok(())
        },
    )
    .method(
        "pay.redeem_input",
        |app: App, args: PayRawInputArgs| async move {
            app.state::<Pay>().redeem_input(&args.raw);
            Ok(())
        },
    )
    .method(
        "pay.redeem_submit",
        |app: App, args: PayRedeemSubmitArgs| async move {
            app.state::<Pay>().redeem_submit(args.code).await;
            Ok(())
        },
    )
    .method(
        "pay.shared_join",
        |app: App, args: PayCodeArgs| async move {
            app.state::<Pay>().shared_join(&args.code).await;
            Ok(())
        },
    )
    .method("pay.shared_leave", |app: App, _: ()| async move {
        app.state::<Pay>().shared_leave().await;
        Ok(())
    })
    .method(
        "pay.shared_remove",
        |app: App, args: PaySharedMemberArgs| async move {
            app.state::<Pay>().shared_remove(&args.member).await;
            Ok(())
        },
    )
    .method(
        "pay.shared_regenerate_invite",
        |app: App, _: ()| async move {
            app.state::<Pay>().shared_regenerate_invite().await;
            Ok(())
        },
    )
    .method(
        "pay.shared_preview",
        |app: App, args: PaySharedPreviewArgs| async move {
            app.state::<Pay>()
                .load_shared_preview(args.tier, &args.plan_id)
                .await;
            Ok(())
        },
    );
}

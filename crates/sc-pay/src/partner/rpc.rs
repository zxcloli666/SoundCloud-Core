use sc_app::{App, Builder};
use sc_rpc::RpcError;
use serde::Deserialize;
use ts_rs::TS;

use crate::partner::{PartnerAttachResult, PartnerBonusView};
use crate::state::Pay;

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct PayAttachPartnerArgs {
    pub slug: String,
    #[serde(default)]
    pub choice: Option<String>,
    #[serde(default)]
    pub via: Option<String>,
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct PayPartnerChoiceArgs {
    pub choice: String,
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct PayStagePendingRefArgs {
    pub slug: String,
    #[serde(default)]
    pub choice: Option<String>,
}

pub(crate) fn register(app: &mut Builder) {
    app.method("pay.refresh_partner", |app: App, _: ()| async move {
        Ok::<PartnerBonusView, RpcError>(app.state::<Pay>().refresh_partner().await)
    })
    .method(
        "pay.attach_partner",
        |app: App, args: PayAttachPartnerArgs| async move {
            Ok::<PartnerAttachResult, RpcError>(
                app.state::<Pay>()
                    .attach_partner(&args.slug, args.choice, args.via)
                    .await,
            )
        },
    )
    .method(
        "pay.set_partner_choice",
        |app: App, args: PayPartnerChoiceArgs| async move {
            app.state::<Pay>().set_partner_choice(&args.choice).await
        },
    )
    .method(
        "pay.stage_pending_ref",
        |app: App, args: PayStagePendingRefArgs| async move {
            app.state::<Pay>().stage_pending_ref(args.slug, args.choice)
        },
    );
}

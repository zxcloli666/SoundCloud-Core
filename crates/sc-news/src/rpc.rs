use sc_app::{App, Builder};
use sc_rpc::RpcError;

use crate::NewsHandle;
use crate::model::{NewsActArgs, NewsActResult, NewsIdArgs, NewsMarkReadArgs, NewsRefreshArgs};

pub(crate) fn register_methods(app: &mut Builder) {
    app.method("news.refresh", rpc_refresh)
        .method("news.mark_read", rpc_mark_read)
        .method("news.mark_seen", rpc_mark_seen)
        .method("news.dismiss", rpc_dismiss)
        .method("news.act", rpc_act);
}

async fn rpc_refresh(app: App, args: Option<NewsRefreshArgs>) -> Result<(), RpcError> {
    let manual = args.and_then(|a| a.manual).unwrap_or(true);
    app.state::<NewsHandle>().refresh(manual).await;
    Ok(())
}

async fn rpc_mark_read(app: App, args: Option<NewsMarkReadArgs>) -> Result<(), RpcError> {
    let ids = args.and_then(|a| a.ids);
    app.state::<NewsHandle>().mark_read(ids.as_deref());
    Ok(())
}

async fn rpc_mark_seen(app: App, args: NewsIdArgs) -> Result<(), RpcError> {
    app.state::<NewsHandle>().mark_seen(&args.id);
    Ok(())
}

async fn rpc_dismiss(app: App, args: NewsIdArgs) -> Result<(), RpcError> {
    app.state::<NewsHandle>().dismiss(&args.id);
    Ok(())
}

async fn rpc_act(app: App, args: NewsActArgs) -> Result<NewsActResult, RpcError> {
    let handle = app.state::<NewsHandle>().clone();
    Ok(handle.act(&app, &args.item_id, &args.action_id).await)
}

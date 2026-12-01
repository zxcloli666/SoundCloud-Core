use sc_app::{App, Builder};
use sc_rpc::RpcError;

use crate::types::{
    VideoClaimArgs, VideoEnvArgs, VideoErrorArgs, VideoLimitArgs, VideoReleaseArgs,
    VideoReportArgs, VideoRetryArgs, VideoUrlArgs,
};
use crate::video::Video;

pub(crate) fn register_methods(app: &mut Builder) {
    app.method("video.fetch", fetch)
        .method("video.ahead", ahead)
        .method("video.cache_size", cache_size)
        .method("video.cache_clear", cache_clear)
        .method("video.cache_enforce_limit", cache_enforce_limit)
        .method("video.report", report)
        .method("video.media_error", media_error)
        .method("video.retry", retry)
        .method("video.claim", claim)
        .method("video.release", release)
        .method("video.set_env", set_env);
}

fn failed(message: String) -> RpcError {
    RpcError::new("video", message)
}

async fn fetch(app: App, args: VideoUrlArgs) -> Result<String, RpcError> {
    app.state::<Video>().fetch(&args.url).await.map_err(failed)
}

async fn ahead(app: App, args: VideoUrlArgs) -> Result<(), RpcError> {
    app.state::<Video>().ahead(&args.url).map_err(failed)
}

async fn cache_size(app: App, _: ()) -> Result<u64, RpcError> {
    app.state::<Video>().cache_size().await.map_err(failed)
}

async fn cache_clear(app: App, _: ()) -> Result<u32, RpcError> {
    app.state::<Video>().cache_clear().await.map_err(failed)
}

async fn cache_enforce_limit(app: App, args: VideoLimitArgs) -> Result<u64, RpcError> {
    app.state::<Video>()
        .enforce_limit(args.limit_mb)
        .await
        .map_err(failed)
}

async fn report(app: App, args: VideoReportArgs) -> Result<(), RpcError> {
    app.state::<Video>().report(args);
    Ok(())
}

async fn media_error(app: App, args: VideoErrorArgs) -> Result<(), RpcError> {
    app.state::<Video>().media_error(args);
    Ok(())
}

async fn retry(app: App, args: Option<VideoRetryArgs>) -> Result<(), RpcError> {
    app.state::<Video>().retry(args.and_then(|a| a.track));
    Ok(())
}

async fn claim(app: App, args: VideoClaimArgs) -> Result<(), RpcError> {
    app.state::<Video>().claim(args.id, args.host);
    Ok(())
}

async fn release(app: App, args: VideoReleaseArgs) -> Result<(), RpcError> {
    app.state::<Video>().release(&args.id);
    Ok(())
}

async fn set_env(app: App, args: VideoEnvArgs) -> Result<(), RpcError> {
    app.state::<Video>().set_env(args);
    Ok(())
}

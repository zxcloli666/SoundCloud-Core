use sc_app::{App, Builder};
use sc_rpc::RpcError;

use super::Channel;
use super::types::{
    PlayerPreviewPause, PlayerPreviewPlay, PlayerPreviewStarted, PlayerPreviewStop,
    PlayerPreviewVolume,
};

pub(super) fn register(app: &mut Builder) {
    app.method(
        "preview.play",
        |app: App, args: PlayerPreviewPlay| async move {
            app.state::<Channel>()
                .play(args)
                .await
                .map(|started: PlayerPreviewStarted| started)
        },
    )
    .method(
        "preview.stop",
        |app: App, args: PlayerPreviewStop| async move {
            app.state::<Channel>().stop(args);
            Ok::<_, RpcError>(())
        },
    )
    .method(
        "preview.pause",
        |app: App, args: PlayerPreviewPause| async move {
            app.state::<Channel>().pause(args.paused);
            Ok::<_, RpcError>(())
        },
    )
    .method(
        "preview.set_volume",
        |app: App, args: PlayerPreviewVolume| async move {
            app.state::<Channel>().set_volume(args.volume);
            Ok::<_, RpcError>(())
        },
    );
}

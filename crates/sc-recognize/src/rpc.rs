use std::path::PathBuf;

use sc_app::{App, Builder};
use sc_rpc::RpcError;

use crate::handle::Recognize;
use crate::model::{
    RecognizeFileArgs, RecognizeHistoryRemoveArgs, RecognizeOpenSettingsArgs, RecognizeStartArgs,
};
use crate::ports::CaptureError;

type Done = Result<(), RpcError>;

pub(crate) fn register_methods(app: &mut Builder) {
    app.method(
        "recognize.start",
        |app: App, args: RecognizeStartArgs| async move {
            app.state::<Recognize>().start(args.source);
            Done::Ok(())
        },
    )
    .method(
        "recognize.start_file",
        |app: App, args: RecognizeFileArgs| async move {
            let trimmed = args.path.trim();
            if trimmed.is_empty() {
                return Err(RpcError::new(RpcError::BAD_ARGS, "audio path is empty"));
            }
            app.state::<Recognize>().start_file(PathBuf::from(trimmed));
            Done::Ok(())
        },
    )
    .method("recognize.stop", |app: App, _: ()| async move {
        app.state::<Recognize>().stop();
        Done::Ok(())
    })
    .method("recognize.clear_result", |app: App, _: ()| async move {
        app.state::<Recognize>().clear_result();
        Done::Ok(())
    })
    .method(
        "recognize.history_remove",
        |app: App, args: RecognizeHistoryRemoveArgs| async move {
            app.state::<Recognize>().history_remove(&args.id);
            Done::Ok(())
        },
    )
    .method("recognize.history_clear", |app: App, _: ()| async move {
        app.state::<Recognize>().history_clear();
        Done::Ok(())
    })
    .method(
        "recognize.open_settings",
        |app: App, args: RecognizeOpenSettingsArgs| async move {
            app.state::<Recognize>()
                .open_settings(args.source)
                .map_err(map_capture_error)
        },
    );
}

fn map_capture_error(err: CaptureError) -> RpcError {
    match err {
        CaptureError::PermissionDenied => RpcError::new("permission_denied", err.to_string()),
        CaptureError::Unavailable => RpcError::new("unavailable", err.to_string()),
        CaptureError::NoDevice => RpcError::new("no_device", err.to_string()),
        CaptureError::Other(msg) => RpcError::internal(msg),
    }
}

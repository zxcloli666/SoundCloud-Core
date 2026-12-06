use sc_app::{App, Builder};
use sc_rpc::RpcError;

use crate::args::{LibraryExportPick, LibraryId, LibraryPick, LibrarySavePick};
use crate::library::Library;
use crate::upload::UploadFields;

type Done = Result<(), RpcError>;

pub(super) fn register_files(app: &mut Builder) {
    app.method(
        "library.export_pick",
        |app: App, args: LibraryExportPick| async move {
            app.state::<Library>()
                .export_pick(
                    args.key,
                    &args.title,
                    args.format,
                    args.dialog.unwrap_or_default(),
                )
                .await
        },
    )
    .method("library.export_cancel", |app: App, _: ()| async move {
        app.state::<Library>().cancel_export();
        Done::Ok(())
    })
    .method("library.export_reveal", |app: App, _: ()| async move {
        app.state::<Library>().reveal_export()
    })
    .method(
        "library.save_track_pick",
        |app: App, args: LibrarySavePick| async move {
            app.state::<Library>()
                .save_track_pick(&args.urn, args.dialog.unwrap_or_default())
                .await
        },
    )
    .method(
        "library.save_cover_pick",
        |app: App, args: LibrarySavePick| async move {
            app.state::<Library>()
                .save_cover_pick(&args.urn, args.dialog.unwrap_or_default())
                .await
        },
    );
    register_uploads(app);
}

fn register_uploads(app: &mut Builder) {
    app.method(
        "library.upload_audio_pick",
        |app: App, args: LibraryPick| async move {
            app.state::<Library>()
                .upload_audio_pick(args.dialog.unwrap_or_default())
                .await
        },
    )
    .method(
        "library.upload_artwork_pick",
        |app: App, args: LibraryPick| async move {
            app.state::<Library>()
                .upload_artwork_pick(args.dialog.unwrap_or_default())
                .await
        },
    )
    .method(
        "library.upload_artwork_drop",
        |app: App, _: ()| async move {
            app.state::<Library>().upload_artwork_drop();
            Done::Ok(())
        },
    )
    .method(
        "library.upload_draft_drop",
        |app: App, _: ()| async move {
            app.state::<Library>().upload_draft_drop();
            Done::Ok(())
        },
    )
    .method(
        "library.upload_start",
        |app: App, args: UploadFields| async move {
            app.state::<Library>().start_drafted_upload(args)
        },
    )
    .method(
        "library.upload_cancel",
        |app: App, args: LibraryId| async move {
            app.state::<Library>().cancel_upload(&args.id);
            Done::Ok(())
        },
    )
    .method(
        "library.upload_retry",
        |app: App, args: LibraryId| async move { app.state::<Library>().retry_upload(&args.id) },
    )
    .method(
        "library.upload_reset",
        |app: App, args: LibraryId| async move {
            app.state::<Library>().reset_upload(&args.id);
            Done::Ok(())
        },
    );
}

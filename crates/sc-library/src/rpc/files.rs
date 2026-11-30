use sc_app::{App, Builder};
use sc_rpc::RpcError;

use crate::args::{LibraryExport, LibraryId, LibrarySave, LibraryText, LibraryUrn};
use crate::export::SaveNames;
use crate::library::Library;
use crate::upload::{UploadRequest, title_from_file};

type Done = Result<(), RpcError>;
type Id = Result<String, RpcError>;

pub(super) fn register_files(app: &mut Builder) {
    app.method(
        "library.export",
        |app: App, args: LibraryExport| async move {
            Result::<bool, RpcError>::Ok(app.state::<Library>().export_collection(
                args.key,
                &args.title,
                args.format,
                &args.root,
            ))
        },
    )
    .method("library.export_cancel", |app: App, _: ()| async move {
        app.state::<Library>().cancel_export();
        Done::Ok(())
    })
    .method(
        "library.save_names",
        |app: App, args: LibraryUrn| async move {
            Result::<Option<SaveNames>, RpcError>::Ok(app.state::<Library>().save_names(&args.urn))
        },
    )
    .method(
        "library.save_track",
        |app: App, args: LibrarySave| async move {
            app.state::<Library>()
                .save_track(&args.urn, &args.dest)
                .await
        },
    )
    .method(
        "library.save_cover",
        |app: App, args: LibrarySave| async move {
            app.state::<Library>()
                .save_cover(&args.urn, &args.dest)
                .await
        },
    )
    .method(
        "library.upload_start",
        |app: App, args: UploadRequest| async move { app.state::<Library>().start_upload(args) },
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
    )
    .method(
        "library.upload_title",
        |_: App, args: LibraryText| async move { Id::Ok(title_from_file(&args.text)) },
    );
}

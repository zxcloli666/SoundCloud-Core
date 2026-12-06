use sc_app::{App, Builder, PickText};

use crate::args::{
    LocalFilterArg, LocalIdArg, LocalIdsArg, LocalOpenPlaylistArg, LocalPlayArg,
    LocalPlaylistCreateArg, LocalPlaylistRenameArg, LocalPlaylistTracksArg, LocalQueryArg,
    LocalSortArg,
};
use crate::local::Local;

pub(crate) fn register_methods(app: &mut Builder) {
    app.method(
        "local.pick_files",
        |app: App, arg: Option<PickText>| async move {
            app.state::<Local>()
                .pick_files(arg.unwrap_or_default())
                .await
        },
    );
    app.method(
        "local.pick_folders",
        |app: App, arg: Option<PickText>| async move {
            app.state::<Local>()
                .pick_folders(arg.unwrap_or_default())
                .await
        },
    );
    app.method("local.rescan", |app: App, _: ()| async move {
        Ok(app.state::<Local>().rescan().await)
    });
    app.method("local.check_missing", |app: App, _: ()| async move {
        Ok(app.state::<Local>().check_missing().await)
    });
    app.method(
        "local.remove_tracks",
        |app: App, arg: LocalIdsArg| async move {
            app.state::<Local>().remove_tracks(arg.ids);
            Ok(())
        },
    );
    app.method(
        "local.remove_folder",
        |app: App, arg: LocalIdArg| async move { app.state::<Local>().remove_folder(&arg.id) },
    );
    app.method("local.clear_import", |app: App, _: ()| async move {
        app.state::<Local>().clear_import_result();
        Ok(())
    });
    app.method("local.reveal", |app: App, arg: LocalIdArg| async move {
        app.state::<Local>().reveal(&arg.id)
    });
    app.method("local.reorder", |app: App, arg: LocalIdsArg| async move {
        app.state::<Local>().reorder(arg.ids);
        Ok(())
    });
    app.method(
        "local.playlist_create",
        |app: App, arg: LocalPlaylistCreateArg| async move {
            app.state::<Local>()
                .create_playlist(arg.title, arg.track_ids)
        },
    );
    app.method(
        "local.playlist_rename",
        |app: App, arg: LocalPlaylistRenameArg| async move {
            app.state::<Local>().rename_playlist(&arg.id, arg.title)
        },
    );
    app.method(
        "local.playlist_delete",
        |app: App, arg: LocalIdArg| async move { app.state::<Local>().delete_playlist(&arg.id) },
    );
    app.method(
        "local.playlist_add",
        |app: App, arg: LocalPlaylistTracksArg| async move {
            app.state::<Local>().add_to_playlist(&arg.id, arg.track_ids)
        },
    );
    app.method(
        "local.playlist_remove",
        |app: App, arg: LocalPlaylistTracksArg| async move {
            app.state::<Local>()
                .remove_from_playlist(&arg.id, arg.track_ids)
        },
    );
    app.method(
        "local.playlist_reorder",
        |app: App, arg: LocalPlaylistTracksArg| async move {
            app.state::<Local>()
                .reorder_playlist(&arg.id, arg.track_ids)
        },
    );
    app.method(
        "local.set_query",
        |app: App, arg: LocalQueryArg| async move {
            app.state::<Local>().set_query(arg.query);
            Ok(())
        },
    );
    app.method("local.set_sort", |app: App, arg: LocalSortArg| async move {
        app.state::<Local>().set_sort(arg.sort);
        Ok(())
    });
    app.method(
        "local.set_filter",
        |app: App, arg: LocalFilterArg| async move {
            app.state::<Local>().set_filter(arg.filter);
            Ok(())
        },
    );
    app.method(
        "local.open_playlist",
        |app: App, arg: LocalOpenPlaylistArg| async move {
            app.state::<Local>().open_playlist(arg.id);
            Ok(())
        },
    );
    app.method(
        "local.set_selection",
        |app: App, arg: LocalIdsArg| async move {
            app.state::<Local>().set_selection(arg.ids);
            Ok(())
        },
    );
    app.method(
        "local.toggle_selection",
        |app: App, arg: LocalIdArg| async move {
            app.state::<Local>().toggle_selection(arg.id);
            Ok(())
        },
    );
    app.method("local.clear_selection", |app: App, _: ()| async move {
        app.state::<Local>().clear_selection();
        Ok(())
    });
    app.method(
        "local.play",
        |app: App, arg: Option<LocalPlayArg>| async move {
            let arg = arg.unwrap_or_default();
            app.state::<Local>().play(
                arg.id,
                arg.scope.unwrap_or_default(),
                arg.playlist_id,
                arg.urns,
                arg.shuffle,
            )
        },
    );
    app.method("local.play_next", |app: App, arg: LocalIdsArg| async move {
        app.state::<Local>().play_next(arg.ids)
    });
}

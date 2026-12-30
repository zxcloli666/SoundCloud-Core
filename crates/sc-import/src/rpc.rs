use sc_app::{App, Builder, PickText};

use crate::args::{
    ImportDetectArg, ImportFindTracksArg, ImportIdArg, ImportSetMatchArg, ImportSpotifyLibraryArg,
    ImportSyncEnableArg, ImportSyncReconnectArg, ImportTextArg, ImportVkLibraryArg,
    ImportYmLibraryArg,
};
use crate::engine::Import;
use crate::types::{ImportDestinationPatch, ImportPrefill, ImportRequest};

pub(crate) fn register_methods(app: &mut Builder) {
    app.method("import.detect", |app: App, arg: ImportDetectArg| async move {
        Ok(app.state::<Import>().detect(&arg.input))
    });
    app.method(
        "import.text_preview",
        |app: App, arg: ImportTextArg| async move {
            Ok(app.state::<Import>().text_preview(&arg.text))
        },
    );
    app.method(
        "import.pick_list_file",
        |app: App, arg: Option<PickText>| async move {
            app.state::<Import>()
                .pick_list_file(arg.unwrap_or_default())
                .await
        },
    );
    app.method(
        "import.ym_library",
        |app: App, arg: Option<ImportYmLibraryArg>| async move {
            let arg = arg.unwrap_or_default();
            app.state::<Import>().ym_library(arg.token).await
        },
    );
    app.method(
        "import.spotify_library",
        |app: App, arg: Option<ImportSpotifyLibraryArg>| async move {
            let arg = arg.unwrap_or_default();
            app.state::<Import>().spotify_library(arg.token).await
        },
    );
    app.method(
        "import.vk_library",
        |app: App, arg: Option<ImportVkLibraryArg>| async move {
            let arg = arg.unwrap_or_default();
            app.state::<Import>().vk_library(arg.token).await
        },
    );
    app.method(
        "import.find_tracks",
        |app: App, arg: ImportFindTracksArg| async move {
            app.state::<Import>().find_tracks(&arg.query).await
        },
    );
    app.method(
        "import.syncable",
        |app: App, arg: ImportRequest| async move { Ok(app.state::<Import>().syncable(&arg)) },
    );
    app.method(
        "import.open_dialog",
        |app: App, arg: Option<ImportPrefill>| async move {
            app.state::<Import>().open_dialog(arg);
            Ok(())
        },
    );
    app.method("import.close_dialog", |app: App, _: ()| async move {
        app.state::<Import>().close_dialog();
        Ok(())
    });
    app.method("import.start", |app: App, arg: ImportRequest| async move {
        app.state::<Import>().start(arg);
        Ok(())
    });
    app.method("import.retry", |app: App, _: ()| async move {
        app.state::<Import>().retry();
        Ok(())
    });
    app.method("import.stop", |app: App, _: ()| async move {
        app.state::<Import>().stop();
        Ok(())
    });
    app.method(
        "import.set_destination",
        |app: App, arg: ImportDestinationPatch| async move {
            app.state::<Import>().set_destination(arg);
            Ok(())
        },
    );
    app.method(
        "import.set_match",
        |app: App, arg: ImportSetMatchArg| async move {
            app.state::<Import>()
                .set_match(arg.position, arg.track_urn, arg.track);
            Ok(())
        },
    );
    app.method("import.save", |app: App, _: ()| async move {
        app.state::<Import>().save();
        Ok(())
    });
    app.method("import.discard", |app: App, _: ()| async move {
        app.state::<Import>().discard();
        Ok(())
    });
    app.method("import.missed_text", |app: App, _: ()| async move {
        Ok(app.state::<Import>().missed_text())
    });
    app.method(
        "import.rerun_history",
        |app: App, arg: ImportIdArg| async move {
            app.state::<Import>().rerun_history(&arg.id);
            Ok(())
        },
    );
    app.method(
        "import.forget_history",
        |app: App, arg: ImportIdArg| async move {
            app.state::<Import>().forget_history(&arg.id);
            Ok(())
        },
    );
    app.method("import.retry_pending", |app: App, _: ()| async move {
        Ok(app.state::<Import>().retry_pending().await)
    });
    app.method(
        "import.sync_enable",
        |app: App, arg: ImportSyncEnableArg| async move {
            Ok(app
                .state::<Import>()
                .sync_enable(&arg.history_id, arg.token)
                .await)
        },
    );
    app.method(
        "import.sync_disable",
        |app: App, arg: ImportIdArg| async move {
            app.state::<Import>().sync_disable(&arg.id).await;
            Ok(())
        },
    );
    app.method(
        "import.sync_resume",
        |app: App, arg: ImportIdArg| async move {
            app.state::<Import>().sync_resume(&arg.id);
            Ok(())
        },
    );
    app.method("import.sync_now", |app: App, arg: ImportIdArg| async move {
        app.state::<Import>().sync_now(&arg.id).await;
        Ok(())
    });
    app.method(
        "import.sync_reconnect",
        |app: App, arg: ImportSyncReconnectArg| async move {
            app.state::<Import>()
                .sync_reconnect(&arg.id, &arg.token)
                .await;
            Ok(())
        },
    );
    app.method("import.sync_disconnect_ym", |app: App, _: ()| async move {
        app.state::<Import>().sync_disconnect_ym().await;
        Ok(())
    });
    app.method("import.sync_acknowledge", |app: App, _: ()| async move {
        app.state::<Import>().sync_acknowledge();
        Ok(())
    });
    app.method(
        "import.sync_forget",
        |app: App, arg: ImportIdArg| async move {
            app.state::<Import>().sync_forget(&arg.id).await;
            Ok(())
        },
    );
}

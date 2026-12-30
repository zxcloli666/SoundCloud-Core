use sc_app::{App, Builder};
use sc_rpc::RpcError;

use crate::args::{
    LibraryAura, LibraryComment, LibraryCommentDelete, LibraryCommentUndo, LibraryCover,
    LibraryDropCopies, LibraryPlaylistArrange, LibraryPlaylistCreate, LibraryPlaylistDetails,
    LibraryPlaylistMove, LibraryPlaylistOrder, LibraryPlaylistTrack, LibraryPlaylistTracks,
    LibrarySharing, LibraryText, LibraryTrackDetails, LibraryUrn,
};
use crate::edits::Visibility;
use crate::edits::duplicates::DuplicateGroup;
use crate::edits::tags::{parse_tags, split_tags};
use crate::library::Library;

type Done = Result<(), RpcError>;
type Answer = Result<bool, RpcError>;
type Words = Result<Vec<String>, RpcError>;

pub(super) fn register_playlists(app: &mut Builder) {
    app.method(
        "library.playlist_create",
        |app: App, args: LibraryPlaylistCreate| async move {
            let sharing = args.sharing.unwrap_or(Visibility::Public);
            let tracks = args.tracks.unwrap_or_default();
            app.state::<Library>()
                .create_playlist(&args.title, sharing, &tracks)
                .await
        },
    )
    .method(
        "library.playlist_add",
        |app: App, args: LibraryPlaylistTrack| async move {
            let library = app.state::<Library>();
            let place = args
                .place
                .unwrap_or_else(|| library.default_playlist_place());
            library
                .add_to_playlist(&args.playlist, &args.track, place)
                .await
        },
    )
    .method(
        "library.playlist_add_many",
        |app: App, args: LibraryPlaylistTracks| async move {
            let library = app.state::<Library>();
            let place = args
                .place
                .unwrap_or_else(|| library.default_playlist_place());
            library
                .add_tracks_to_playlist(&args.playlist, &args.tracks, place)
                .await
        },
    )
    .method(
        "library.playlist_remove",
        |app: App, args: LibraryPlaylistTrack| async move {
            app.state::<Library>()
                .remove_from_playlist(&args.playlist, &args.track)
                .await
        },
    )
    .method(
        "library.playlist_order",
        |app: App, args: LibraryPlaylistOrder| async move {
            app.state::<Library>()
                .order_playlist(&args.playlist, args.tracks)
                .await
        },
    )
    .method(
        "library.playlist_move_track",
        |app: App, args: LibraryPlaylistMove| async move {
            app.state::<Library>()
                .move_playlist_track(&args.playlist, args.from, args.to)
                .await
        },
    )
    .method(
        "library.playlist_drop_copies",
        |app: App, args: LibraryDropCopies| async move {
            app.state::<Library>()
                .drop_playlist_copies(&args.playlist, &args.indices)
                .await
        },
    )
    .method(
        "library.playlist_arrange",
        |app: App, args: LibraryPlaylistArrange| async move {
            app.state::<Library>()
                .arrange_playlist(&args.playlist, args.mode)
                .await
        },
    )
    .method(
        "library.playlist_save_sort",
        |app: App, args: LibraryUrn| async move {
            app.state::<Library>().save_playlist_sort(&args.urn).await
        },
    )
    .method(
        "library.playlist_undo",
        |app: App, args: LibraryUrn| async move {
            app.state::<Library>().undo_playlist_order(&args.urn).await
        },
    )
    .method(
        "library.playlist_duplicates",
        |app: App, args: LibraryUrn| async move {
            Result::<Vec<DuplicateGroup>, RpcError>::Ok(
                app.state::<Library>().playlist_duplicates(&args.urn),
            )
        },
    )
    .method(
        "library.playlist_details",
        |app: App, args: LibraryPlaylistDetails| async move {
            let description = args.description.unwrap_or_default();
            app.state::<Library>()
                .playlist_details(&args.playlist, &args.title, &description)
                .await
        },
    )
    .method(
        "library.playlist_sharing",
        |app: App, args: LibrarySharing| async move {
            app.state::<Library>()
                .playlist_sharing(&args.urn, args.sharing)
                .await
        },
    )
    .method(
        "library.playlist_delete",
        |app: App, args: LibraryUrn| async move {
            app.state::<Library>().delete_playlist(&args.urn).await
        },
    )
    .method(
        "library.cover_send",
        |app: App, args: LibraryCover| async move {
            app.state::<Library>()
                .send_cover(&args.playlist, args.image)
                .await
        },
    )
    .method("library.cover_retry", |app: App, args: LibraryUrn| async move {
        app.state::<Library>().retry_cover(&args.urn).await
    })
    .method("library.cover_drop", |app: App, args: LibraryUrn| async move {
        app.state::<Library>().drop_cover(&args.urn);
        Done::Ok(())
    });
}

pub(super) fn register_tracks(app: &mut Builder) {
    app.method(
        "library.track_details",
        |app: App, args: LibraryTrackDetails| async move {
            app.state::<Library>()
                .track_details(&args.urn, args.details)
                .await
        },
    )
    .method(
        "library.track_sharing",
        |app: App, args: LibrarySharing| async move {
            app.state::<Library>()
                .track_sharing(&args.urn, args.sharing)
                .await
        },
    )
    .method("library.track_delete", |app: App, args: LibraryUrn| async move {
        app.state::<Library>().delete_track(&args.urn).await
    })
    .method("library.tags_parse", |_: App, args: LibraryText| async move {
        Words::Ok(parse_tags(&args.text))
    })
    .method("library.tags_split", |_: App, args: LibraryText| async move {
        Words::Ok(split_tags(&args.text))
    })
    .method(
        "library.comment_post",
        |app: App, args: LibraryComment| async move {
            app.state::<Library>()
                .post_comment(&args.track, &args.body, args.timestamp)
                .await
        },
    )
    .method(
        "library.comment_delete",
        |app: App, args: LibraryCommentDelete| async move {
            Answer::Ok(
                app.state::<Library>()
                    .delete_comment(&args.track, &args.comment),
            )
        },
    )
    .method(
        "library.comment_undo_delete",
        |app: App, args: LibraryCommentUndo| async move {
            Answer::Ok(app.state::<Library>().undo_comment_delete(&args.comment))
        },
    )
    .method("library.aura_set", |app: App, args: LibraryAura| async move {
        let answer: Answer = app
            .state::<Library>()
            .set_aura(&args.aura_id, args.custom_hex)
            .await;
        answer
    });
}

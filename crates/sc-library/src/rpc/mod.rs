mod discovery;
mod edits;
mod files;

use sc_app::{App, Builder};
use sc_rpc::RpcError;

use crate::args::{
    LibraryActionHistoryPage, LibraryBlock, LibraryCommentLikes, LibraryLikeComment, LibraryList,
    LibraryMoments, LibraryMoveSuperlike, LibraryOrder, LibraryOrderReset, LibraryPlay,
    LibraryReact, LibrarySyncRetry, LibraryToggle, LibraryUnblock, LibraryUndoDislike, LibraryUrn,
};
use crate::library::Library;
use crate::reactions::DislikeUndo;
use crate::reactions::moments::ReactionValue;

type Done = Result<(), RpcError>;
type Answer = Result<bool, RpcError>;

pub(crate) fn register_methods(app: &mut Builder) {
    register_lists(app);
    register_reactions(app);
    register_talk(app);
    edits::register_playlists(app);
    edits::register_tracks(app);
    files::register_files(app);
    discovery::register_search(app);
    discovery::register_discover(app);
}

fn register_lists(app: &mut Builder) {
    app.method("library.open", |app: App, args: LibraryList| async move {
        Result::<String, RpcError>::Ok(app.state::<Library>().open(args.key))
    })
    .method("library.close", |app: App, args: LibraryList| async move {
        app.state::<Library>().close(&args.key.normal());
        Done::Ok(())
    })
    .method("library.more", |app: App, args: LibraryList| async move {
        app.state::<Library>().more(&args.key.normal());
        Done::Ok(())
    })
    .method(
        "library.refresh",
        |app: App, args: LibraryList| async move {
            app.state::<Library>().refresh(&args.key.normal());
            Done::Ok(())
        },
    )
    .method("library.play", |app: App, args: LibraryPlay| async move {
        let shuffle = args.shuffle.unwrap_or(false);
        let key = args.key.normal();
        let library = app.state::<Library>();
        let ok = if args.query.is_some() || args.genres.as_ref().is_some_and(|g| !g.is_empty()) {
            let genres = args.genres.unwrap_or_default();
            library
                .play_filtered_genres(&key, args.query.as_deref(), &genres, args.start.as_deref(), shuffle)
                .await
        } else {
            library.play(&key, args.start.as_deref(), shuffle).await
        };
        Answer::Ok(ok)
    })
    .method("library.queue", |app: App, args: LibraryList| async move {
        Answer::Ok(app.state::<Library>().queue(&args.key.normal()).await)
    })
    .method("library.clear_history", |app: App, _: ()| async move {
        Answer::Ok(app.state::<Library>().clear_history().await)
    })
    .method(
        "library.action_history_refresh",
        |app: App, args: LibraryActionHistoryPage| async move {
            Answer::Ok(
                app.state::<Library>()
                    .refresh_action_history(args.limit)
                    .await,
            )
        },
    )
    .method(
        "library.action_history_more",
        |app: App, args: LibraryActionHistoryPage| async move {
            Answer::Ok(
                app.state::<Library>()
                    .more_action_history(args.limit)
                    .await,
            )
        },
    )
    .method(
        "library.action_history_clear",
        |app: App, _: ()| async move {
            Answer::Ok(app.state::<Library>().clear_action_history().await)
        },
    )
    .method("library.block", |app: App, args: LibraryBlock| async move {
        Answer::Ok(app.state::<Library>().block(args.entry).await)
    })
    .method(
        "library.unblock",
        |app: App, args: LibraryUnblock| async move {
            Answer::Ok(app.state::<Library>().unblock(args.kind, &args.id).await)
        },
    )
    .method(
        "library.sync_retry",
        |app: App, args: LibrarySyncRetry| async move {
            Answer::Ok(app.state::<Library>().sync_retry(args.target).await)
        },
    );
}

fn register_reactions(app: &mut Builder) {
    app.method("library.like", |app: App, args: LibraryToggle| async move {
        Answer::Ok(app.state::<Library>().like(&args.urn, args.on).await)
    })
    .method(
        "library.superlike",
        |app: App, args: LibraryToggle| async move {
            Answer::Ok(app.state::<Library>().superlike(&args.urn, args.on).await)
        },
    )
    .method(
        "library.move_superlike",
        |app: App, args: LibraryMoveSuperlike| async move {
            Answer::Ok(
                app.state::<Library>()
                    .move_superlike(&args.from, &args.to)
                    .await,
            )
        },
    )
    .method("library.quota", |app: App, _: ()| async move {
        app.state::<Library>().load_quota(false).await;
        Done::Ok(())
    })
    .method("library.dislike", |app: App, args: LibraryUrn| async move {
        Result::<DislikeUndo, RpcError>::Ok(app.state::<Library>().dislike(&args.urn).await)
    })
    .method(
        "library.undo_dislike",
        |app: App, args: LibraryUndoDislike| async move {
            app.state::<Library>().undo_dislike(args.undo);
            Done::Ok(())
        },
    )
    .method(
        "library.set_disliked",
        |app: App, args: LibraryToggle| async move {
            Answer::Ok(
                app.state::<Library>()
                    .set_disliked(&args.urn, args.on)
                    .await,
            )
        },
    )
    .method(
        "library.follow",
        |app: App, args: LibraryToggle| async move {
            Answer::Ok(app.state::<Library>().follow(&args.urn, args.on).await)
        },
    )
    .method(
        "library.like_playlist",
        |app: App, args: LibraryToggle| async move {
            Answer::Ok(
                app.state::<Library>()
                    .like_playlist(&args.urn, args.on)
                    .await,
            )
        },
    )
    .method(
        "library.like_catalog_album",
        |app: App, args: LibraryToggle| async move {
            Answer::Ok(
                app.state::<Library>()
                    .like_catalog_album(&args.urn, args.on),
            )
        },
    )
    .method("library.check", |app: App, args: LibraryUrn| async move {
        app.state::<Library>().check(&args.urn).await;
        Done::Ok(())
    })
    .method("library.order", |app: App, args: LibraryOrder| async move {
        Answer::Ok(
            app.state::<Library>()
                .order(args.list, &args.urn, args.target)
                .await,
        )
    })
    .method(
        "library.reset_order",
        |app: App, args: LibraryOrderReset| async move {
            Answer::Ok(app.state::<Library>().reset_order(args.list).await)
        },
    );
}

fn register_talk(app: &mut Builder) {
    app.method(
        "library.comment_likes_read",
        |app: App, args: LibraryCommentLikes| async move {
            app.state::<Library>()
                .comment_likes_read(&args.track, args.comments)
                .await;
            Done::Ok(())
        },
    )
    .method(
        "library.like_comment",
        |app: App, args: LibraryLikeComment| async move {
            Answer::Ok(
                app.state::<Library>()
                    .like_comment(&args.track, &args.comment, args.on)
                    .await,
            )
        },
    )
    .method(
        "library.moments_read",
        |app: App, args: LibraryMoments| async move {
            app.state::<Library>()
                .moments_read(&args.track, args.duration_ms, args.at.unwrap_or(0))
                .await;
            Done::Ok(())
        },
    )
    .method("library.react", |app: App, args: LibraryReact| async move {
        Answer::Ok(
            app.state::<Library>()
                .react(&args.track, args.second, &args.value)
                .await,
        )
    })
    .method("library.reaction_values", |app: App, _: ()| async move {
        Result::<Vec<ReactionValue>, RpcError>::Ok(app.state::<Library>().reaction_values().await)
    });
}

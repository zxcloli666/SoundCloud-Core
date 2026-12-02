use sc_app::{App, Builder};
use sc_rpc::RpcError;

use crate::args::{
    LibraryFilter, LibraryGenreAura, LibraryPlayCluster, LibraryRandom, LibraryResolve,
    LibrarySearchFrom, LibrarySearchPrefs, LibrarySearchQuery, LibraryStation, LibraryType,
};
use crate::discovery::genre::{GENRES, GenreAura, GenreChip};
use crate::library::Library;

type Done = Result<(), RpcError>;
type Answer = Result<bool, RpcError>;
type Found = Result<Option<String>, RpcError>;

pub(crate) fn register_search(app: &mut Builder) {
    app.method("library.type", |app: App, args: LibraryType| async move {
        app.state::<Library>()
            .type_query(args.field, &args.text, args.now.unwrap_or(false));
        Done::Ok(())
    })
    .method(
        "library.search_remember",
        |app: App, args: LibrarySearchQuery| async move {
            app.state::<Library>().remember_search(&args.q);
            Done::Ok(())
        },
    )
    .method(
        "library.search_forget",
        |app: App, args: LibrarySearchQuery| async move {
            app.state::<Library>().forget_search(&args.q);
            Done::Ok(())
        },
    )
    .method("library.search_clear", |app: App, _: ()| async move {
        app.state::<Library>().clear_searches();
        Done::Ok(())
    })
    .method(
        "library.search_prefs",
        |app: App, args: LibrarySearchPrefs| async move {
            app.state::<Library>()
                .set_search_prefs(args.mode, args.view, args.layout);
            Done::Ok(())
        },
    )
    .method(
        "library.search_from",
        |app: App, args: LibrarySearchFrom| async move {
            app.state::<Library>()
                .search_from(&args.urn, args.moments.unwrap_or(false));
            Done::Ok(())
        },
    )
    .method(
        "library.resolve",
        |app: App, args: LibraryResolve| async move {
            Found::Ok(app.state::<Library>().resolve(&args.url).await)
        },
    )
    .method(
        "library.filter",
        |app: App, args: LibraryFilter| async move {
            Result::<Vec<String>, RpcError>::Ok(
                app.state::<Library>().filter(&args.key.normal(), &args.q),
            )
        },
    );
}

pub(crate) fn register_discover(app: &mut Builder) {
    app.method(
        "library.play_cluster",
        |app: App, args: LibraryPlayCluster| async move {
            Answer::Ok(
                app.state::<Library>()
                    .play_cluster(&args.key.normal(), args.cluster, &args.start)
                    .await,
            )
        },
    )
    .method(
        "library.home_station",
        |app: App, args: LibraryStation| async move {
            app.state::<Library>().pick_station(args.station);
            Done::Ok(())
        },
    )
    .method(
        "library.play_station",
        |app: App, args: LibraryStation| async move {
            Answer::Ok(app.state::<Library>().play_station(args.station).await)
        },
    )
    .method("library.play_featured", |app: App, _: ()| async move {
        Answer::Ok(app.state::<Library>().play_featured().await)
    })
    .method(
        "library.random",
        |app: App, args: LibraryRandom| async move {
            Found::Ok(app.state::<Library>().random(args.kind).await)
        },
    )
    .method(
        "library.genre_aura",
        |app: App, args: LibraryGenreAura| async move {
            Result::<GenreAura, RpcError>::Ok(app.state::<Library>().genre_aura(
                &args.urns,
                args.count as usize,
                args.fallback.as_deref(),
            ))
        },
    )
    .method("library.genres", |_: App, _: ()| async move {
        Result::<Vec<GenreChip>, RpcError>::Ok(GENRES.to_vec())
    });
}

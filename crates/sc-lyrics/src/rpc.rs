use sc_app::{App, Builder};
use sc_rpc::RpcError;

use crate::args::{
    LyricsFindQuery, LyricsFindUse, LyricsOffsetSet, LyricsOffsetStep, LyricsPaste, LyricsSwitch,
    LyricsText, LyricsUrn,
};
use crate::lyrics::Lyrics;
use crate::offsets::step_offset;
use crate::own_text::{check, input_of};
use crate::view::OwnCheck;

type Done = Result<(), RpcError>;

pub(crate) fn register_methods(app: &mut Builder) {
    register_load(app);
    register_offset(app);
    register_own(app);
    register_find(app);
}

fn register_load(app: &mut Builder) {
    app.method("lyrics.open", |app: App, args: LyricsUrn| async move {
        app.state::<Lyrics>().open(&args.urn);
        Done::Ok(())
    })
    .method("lyrics.close", |app: App, args: LyricsUrn| async move {
        app.state::<Lyrics>().close(&args.urn);
        Done::Ok(())
    })
    .method("lyrics.retry", |app: App, args: LyricsUrn| async move {
        app.state::<Lyrics>().retry(&args.urn);
        Done::Ok(())
    })
    .method("lyrics.align", |app: App, args: LyricsUrn| async move {
        app.state::<Lyrics>().request_align(&args.urn);
        Done::Ok(())
    })
    .method("lyrics.follow", |app: App, args: LyricsSwitch| async move {
        app.state::<Lyrics>().follow(args.on);
        Done::Ok(())
    })
    .method(
        "lyrics.follow_comments",
        |app: App, args: LyricsSwitch| async move {
            app.state::<Lyrics>().follow_comments(args.on);
            Done::Ok(())
        },
    );
}

fn register_offset(app: &mut Builder) {
    app.method(
        "lyrics.set_offset",
        |app: App, args: LyricsOffsetSet| async move {
            if !args.seconds.is_finite() {
                return Err(RpcError::new(
                    RpcError::BAD_ARGS,
                    "the offset is not a number",
                ));
            }
            app.state::<Lyrics>().set_offset(&args.urn, args.seconds);
            Done::Ok(())
        },
    )
    .method(
        "lyrics.step_offset",
        |app: App, args: LyricsOffsetStep| async move {
            let lyrics = app.state::<Lyrics>();
            let next = step_offset(lyrics.offset(&args.urn), args.direction);
            lyrics.set_offset(&args.urn, next);
            Done::Ok(())
        },
    );
}

fn register_own(app: &mut Builder) {
    app.method("lyrics.check", |_: App, args: LyricsText| async move {
        Result::<OwnCheck, RpcError>::Ok(check(&args.text))
    })
    .method("lyrics.edit_text", |app: App, args: LyricsUrn| async move {
        Result::<String, RpcError>::Ok(app.state::<Lyrics>().edit_text(&args.urn))
    })
    .method("lyrics.paste", |app: App, args: LyricsPaste| async move {
        let verdict = check(&args.text);
        if !verdict.can_save {
            return Err(RpcError::new("unsavable", "the text cannot be saved"));
        }
        app.state::<Lyrics>()
            .save_own(&args.urn, input_of(&args.text, &verdict))
    })
    .method("lyrics.reset", |app: App, args: LyricsUrn| async move {
        app.state::<Lyrics>().remove_own(&args.urn).await
    });
}

fn register_find(app: &mut Builder) {
    app.method("lyrics.find_open", |app: App, args: LyricsUrn| async move {
        app.state::<Lyrics>().find_open(&args.urn);
        Done::Ok(())
    })
    .method(
        "lyrics.find_type",
        |app: App, args: LyricsFindQuery| async move {
            app.state::<Lyrics>().find_type(&args.query);
            Done::Ok(())
        },
    )
    .method("lyrics.find_retry", |app: App, _: ()| async move {
        app.state::<Lyrics>().find_retry();
        Done::Ok(())
    })
    .method("lyrics.find_close", |app: App, _: ()| async move {
        app.state::<Lyrics>().find_close();
        Done::Ok(())
    })
    .method(
        "lyrics.find_use",
        |app: App, args: LyricsFindUse| async move {
            app.state::<Lyrics>().find_use(args.lrclib_id)
        },
    );
}

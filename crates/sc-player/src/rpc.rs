use sc_app::{App, Builder};
use sc_rpc::RpcError;

use crate::args::{
    PlayerAbCycle, PlayerAbNudge, PlayerAdd, PlayerContext, PlayerIndex, PlayerMove, PlayerOrigin,
    PlayerPitch, PlayerPitchMode, PlayerPlay, PlayerPlayAt, PlayerRate, PlayerRepeat, PlayerSeek,
    PlayerShuffle, PlayerSleepStart, PlayerTrack, PlayerTracks, PlayerTrimClear, PlayerTrimSet,
    PlayerVolume,
};
use crate::player::Player;
use crate::recommend::WavePreviewAsk;
use crate::sleep::SLEEP_MOST;

type Done = Result<(), RpcError>;

pub(crate) fn register_methods(app: &mut Builder) {
    register_playback(app);
    register_sound(app);
    register_queue(app);
    register_sleep(app);
    register_wave(app);
}

fn register_wave(app: &mut Builder) {
    app.method(
        "player.wave_preview",
        |app: App, args: Option<WavePreviewAsk>| async move {
            app.state::<Player>()
                .wave_preview(args.unwrap_or_default())
                .await
                .map_err(|err| RpcError::internal(err.to_string()))
        },
    );
}

fn register_sleep(app: &mut Builder) {
    app.method(
        "sleep.start",
        |app: App, args: PlayerSleepStart| async move {
            if !(1..=SLEEP_MOST).contains(&args.minutes) {
                return Err(RpcError::new(
                    "bad_minutes",
                    format!("minutes must be 1 to {SLEEP_MOST}"),
                ));
            }
            app.state::<Player>().sleep_start(args.minutes);
            Done::Ok(())
        },
    )
    .method("sleep.at_track_end", |app: App, _: ()| async move {
        app.state::<Player>().sleep_at_track_end();
        Done::Ok(())
    })
    .method("sleep.cancel", |app: App, _: ()| async move {
        app.state::<Player>().sleep_cancel();
        Done::Ok(())
    });
}

fn register_playback(app: &mut Builder) {
    app.method("player.play", |app: App, args: PlayerPlay| async move {
        app.state::<Player>()
            .play(args.track, args.queue, args.context);
        Done::Ok(())
    })
    .method(
        "player.play_at",
        |app: App, args: PlayerPlayAt| async move {
            app.state::<Player>().play_at(args.track, args.at);
            Done::Ok(())
        },
    )
    .method(
        "player.play_index",
        |app: App, args: PlayerIndex| async move {
            app.state::<Player>().play_index(args.index);
            Done::Ok(())
        },
    )
    .method("player.pause", |app: App, _: ()| async move {
        app.state::<Player>().pause();
        Done::Ok(())
    })
    .method("player.resume", |app: App, _: ()| async move {
        app.state::<Player>().resume();
        Done::Ok(())
    })
    .method("player.toggle", |app: App, _: ()| async move {
        app.state::<Player>().toggle();
        Done::Ok(())
    })
    .method("player.next", |app: App, _: ()| async move {
        app.state::<Player>().next();
        Done::Ok(())
    })
    .method("player.prev", |app: App, _: ()| async move {
        app.state::<Player>().prev();
        Done::Ok(())
    })
    .method("player.seek", |app: App, args: PlayerSeek| async move {
        app.state::<Player>().seek(args.pos);
        Done::Ok(())
    })
    .method(
        "player.replace_track",
        |app: App, args: PlayerTrack| async move {
            app.state::<Player>().replace_track(args.track);
            Done::Ok(())
        },
    );
}

fn register_sound(app: &mut Builder) {
    app.method(
        "player.set_volume",
        |app: App, args: PlayerVolume| async move {
            app.state::<Player>().set_volume(args.volume);
            Done::Ok(())
        },
    )
    .method("player.reset_volume", |app: App, _: ()| async move {
        app.state::<Player>().reset_volume();
        Done::Ok(())
    })
    .method("player.toggle_mute", |app: App, _: ()| async move {
        app.state::<Player>().toggle_mute();
        Done::Ok(())
    })
    .method("player.set_rate", |app: App, args: PlayerRate| async move {
        app.state::<Player>().set_rate(args.rate);
        Done::Ok(())
    })
    .method("player.reset_rate", |app: App, _: ()| async move {
        app.state::<Player>().reset_rate();
        Done::Ok(())
    })
    .method(
        "player.set_pitch",
        |app: App, args: PlayerPitch| async move {
            app.state::<Player>().set_pitch(args.semitones);
            Done::Ok(())
        },
    )
    .method("player.reset_pitch", |app: App, _: ()| async move {
        app.state::<Player>().reset_pitch();
        Done::Ok(())
    })
    .method(
        "player.set_pitch_mode",
        |app: App, args: PlayerPitchMode| async move {
            app.state::<Player>().set_pitch_mode(args.mode);
            Done::Ok(())
        },
    )
    .method(
        "player.ab_cycle",
        |app: App, args: PlayerAbCycle| async move {
            let player = app.state::<Player>();
            player.ab_cycle(args.pos.unwrap_or_else(|| player.position()));
            Done::Ok(())
        },
    )
    .method(
        "player.ab_nudge",
        |app: App, args: PlayerAbNudge| async move {
            app.state::<Player>().ab_nudge(args.bound, args.value);
            Done::Ok(())
        },
    )
    .method("player.ab_clear", |app: App, _: ()| async move {
        app.state::<Player>().ab_clear();
        Done::Ok(())
    })
    .method(
        "player.set_trim",
        |app: App, args: PlayerTrimSet| async move {
            let urn = args
                .urn
                .as_deref()
                .map(str::trim)
                .filter(|urn| !urn.is_empty())
                .map(str::to_owned)
                .or_else(|| app.state::<Player>().now().track)
                .ok_or_else(|| RpcError::new(RpcError::BAD_ARGS, "no track to trim"))?;
            let trim = sc_settings::TrackTrim {
                start_ms: args.start_ms,
                end_ms: args.end_ms,
            }
            .normalized();
            app.state::<sc_settings::SettingsHandle>()
                .update(|settings| {
                    match trim {
                        Some(clean) => {
                            settings.track_trims.insert(urn.clone(), clean);
                        }
                        None => {
                            settings.track_trims.remove(&urn);
                        }
                    }
                    Ok(())
                })
                .map_err(|err| RpcError::new(RpcError::BAD_ARGS, err))?;
            Result::<Option<sc_settings::TrackTrim>, RpcError>::Ok(trim)
        },
    )
    .method(
        "player.clear_trim",
        |app: App, args: Option<PlayerTrimClear>| async move {
            let urn = args
                .and_then(|args| args.urn)
                .as_deref()
                .map(str::trim)
                .filter(|urn| !urn.is_empty())
                .map(str::to_owned)
                .or_else(|| app.state::<Player>().now().track);
            if let Some(urn) = urn {
                app.state::<sc_settings::SettingsHandle>()
                    .update(|settings| {
                        settings.track_trims.remove(&urn);
                        Ok(())
                    })
                    .map_err(|err| RpcError::new(RpcError::BAD_ARGS, err))?;
            }
            Done::Ok(())
        },
    );
}

fn register_queue(app: &mut Builder) {
    app.method(
        "player.set_queue",
        |app: App, args: PlayerTracks| async move {
            app.state::<Player>().set_queue(args.tracks);
            Done::Ok(())
        },
    )
    .method("player.queue_add", |app: App, args: PlayerAdd| async move {
        app.state::<Player>().add(args.tracks, args.origin);
        Done::Ok(())
    })
    .method(
        "player.queue_add_next",
        |app: App, args: PlayerTracks| async move {
            app.state::<Player>().add_next(args.tracks);
            Done::Ok(())
        },
    )
    .method(
        "player.queue_add_end",
        |app: App, args: PlayerTracks| async move {
            app.state::<Player>().add_end(args.tracks);
            Done::Ok(())
        },
    )
    .method(
        "player.queue_set_origin",
        |app: App, args: PlayerOrigin| async move {
            app.state::<Player>().set_origin(&args.urn, args.origin);
            Done::Ok(())
        },
    )
    .method(
        "player.queue_remove",
        |app: App, args: PlayerIndex| async move {
            app.state::<Player>().remove(args.index);
            Done::Ok(())
        },
    )
    .method(
        "player.queue_move",
        |app: App, args: PlayerMove| async move {
            let moved = app
                .state::<Player>()
                .move_with_origin(args.from, args.to, args.moved);
            if moved {
                Done::Ok(())
            } else {
                Err(RpcError::new(
                    "queue_changed",
                    "queue changed before the move",
                ))
            }
        },
    )
    .method("player.queue_clear", |app: App, _: ()| async move {
        Ok::<usize, RpcError>(app.state::<Player>().clear())
    })
    .method("player.queue_undo_clear", |app: App, _: ()| async move {
        Ok::<bool, RpcError>(app.state::<Player>().undo_clear())
    })
    .method(
        "player.set_context",
        |app: App, args: PlayerContext| async move {
            app.state::<Player>().set_context(args.context);
            Done::Ok(())
        },
    )
    .method("player.toggle_shuffle", |app: App, _: ()| async move {
        app.state::<Player>().toggle_shuffle();
        Done::Ok(())
    })
    .method(
        "player.set_shuffle",
        |app: App, args: PlayerShuffle| async move {
            app.state::<Player>().set_shuffle(args.on);
            Done::Ok(())
        },
    )
    .method("player.toggle_repeat", |app: App, _: ()| async move {
        app.state::<Player>().toggle_repeat();
        Done::Ok(())
    })
    .method(
        "player.set_repeat",
        |app: App, args: PlayerRepeat| async move {
            app.state::<Player>().set_repeat(args.mode);
            Done::Ok(())
        },
    );
}

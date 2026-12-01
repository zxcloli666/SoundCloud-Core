use sc_app::{App, Builder};
use sc_rpc::RpcError;

use crate::args::{
    SoundBand, SoundEffect, SoundEqFormat, SoundEqPick, SoundEqSave, SoundEqText, SoundPointer,
    SoundPreamp, SoundPresetId, SoundPresetName, SoundSwitch,
};
use crate::fx::FxPatch;
use crate::sound::Sound;

type Done = Result<(), RpcError>;

pub(crate) fn register_methods(app: &mut Builder) {
    register_effects(app);
    register_eq(app);
    register_track(app);
}

fn register_effects(app: &mut Builder) {
    app.method(
        "sound.select_effect",
        |app: App, args: SoundEffect| async move { app.state::<Sound>().select_effect(args.preset) },
    )
    .method("sound.toggle_effects", |app: App, _: ()| async move {
        app.state::<Sound>().toggle_effects()
    })
    .method("sound.set_fx", |app: App, args: FxPatch| async move {
        app.state::<Sound>().set_fx(args)
    })
    .method("sound.reset", |app: App, _: ()| async move {
        app.state::<Sound>().reset()
    });
}

fn register_eq(app: &mut Builder) {
    app.method(
        "sound.set_eq_enabled",
        |app: App, args: SoundSwitch| async move { app.state::<Sound>().set_eq_enabled(args.on) },
    )
    .method("sound.set_eq_band", |app: App, args: SoundBand| async move {
        app.state::<Sound>().set_eq_band(args.band, args.gain)
    })
    .method("sound.eq_pointer", |app: App, args: SoundPointer| async move {
        app.state::<Sound>().eq_pointer(args.x, args.y, args.band)
    })
    .method("sound.set_eq_preamp", |app: App, args: SoundPreamp| async move {
        app.state::<Sound>().set_eq_preamp(args.preamp)
    })
    .method(
        "sound.apply_eq_preset",
        |app: App, args: SoundPresetId| async move {
            app.state::<Sound>().apply_eq_preset(&args.id)
        },
    )
    .method("sound.reset_eq", |app: App, _: ()| async move {
        app.state::<Sound>().reset_eq()
    })
    .method(
        "sound.save_eq_preset",
        |app: App, args: SoundPresetName| async move {
            app.state::<Sound>().save_eq_preset(&args.name)
        },
    )
    .method(
        "sound.delete_eq_preset",
        |app: App, args: SoundPresetId| async move {
            app.state::<Sound>().delete_eq_preset(&args.id)
        },
    )
    .method("sound.import_eq", |app: App, args: SoundEqText| async move {
        app.state::<Sound>().import_eq(&args.text)
    })
    .method("sound.export_eq", |app: App, args: SoundEqFormat| async move {
        Ok::<String, RpcError>(app.state::<Sound>().export_eq(args.format))
    })
    .method(
        "sound.import_eq_pick",
        |app: App, args: SoundEqPick| async move {
            app.state::<Sound>()
                .import_eq_pick(args.dialog.unwrap_or_default())
                .await
        },
    )
    .method(
        "sound.save_eq_pick",
        |app: App, args: SoundEqSave| async move {
            app.state::<Sound>()
                .save_eq_pick(args.format, args.dialog.unwrap_or_default())
                .await
        },
    );
}

fn register_track(app: &mut Builder) {
    app.method("sound.remember", |app: App, _: ()| async move {
        app.state::<Sound>().remember()
    })
    .method("sound.forget", |app: App, _: ()| async move {
        app.state::<Sound>().forget();
        Done::Ok(())
    });
}

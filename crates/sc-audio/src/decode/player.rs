use std::sync::Arc;

use rodio::mixer::Mixer;
use rodio::{Player, Source};

use super::{Bytes, open_source, scanned_duration};
use crate::analyser::{AnalyserBuffer, AnalyserSource};
use crate::declick::DeclickSource;
use crate::effects::EffectsSource;
use crate::eq::{EqSource, GainSource};
use crate::error::Error;
use crate::pitch::PitchSource;
use crate::sound::Sound;

pub fn create_player(
    bytes: &Bytes,
    mixer: &Mixer,
    volume: f32,
    normalization_gain: f32,
    start_paused: bool,
    sound: Sound,
    analyser: Arc<AnalyserBuffer>,
) -> Result<(Player, Option<f64>), Error> {
    let player = Player::connect_new(mixer);
    player.set_volume(volume);
    if start_paused {
        player.pause();
    }

    let source = open_source(bytes)?;
    let duration = source
        .total_duration()
        .or_else(|| scanned_duration(bytes))
        .map(|d| d.as_secs_f64());
    player.append(DeclickSource::new(AnalyserSource::new(
        EffectsSource::new(
            EqSource::new(
                PitchSource::new(GainSource::new(source, normalization_gain), sound.pitch),
                sound.eq,
            ),
            sound.effects,
        ),
        analyser,
    )));

    Ok((player, duration))
}

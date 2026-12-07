use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::time::Duration;

use rodio::mixer::Mixer;
use rodio::{Player, Source};

use super::resample::{ResampleSource, SourceTracker};
use super::seek::{SeekControl, SeekSource};
use super::{Bytes, open_source, scanned_duration};
use crate::analyser::{AnalyserBuffer, AnalyserSource};
use crate::clock::OutputFormat;
use crate::declick::DeclickSource;
use crate::effects::EffectsSource;
use crate::eq::{EqSource, GainSource};
use crate::error::Error;
use crate::pitch::PitchSource;
use crate::sound::Sound;

#[derive(Clone, Copy, Debug)]
pub enum StartAt {
    Zero,
    Required(Duration),
    BestEffort(Duration),
}

pub struct BuiltPlayer {
    pub player: Player,
    pub seek: SeekControl,
    pub duration: Option<f64>,
    pub seeked: bool,
}

fn build_chain(
    bytes: &Bytes,
    normalization_gain: f32,
    sound: Sound,
    analyser: Arc<AnalyserBuffer>,
    with_duration: bool,
) -> Result<(impl Source<Item = f32> + Send + 'static, Option<f64>), Error> {
    let source = open_source(bytes)?;
    let duration = if with_duration {
        source
            .total_duration()
            .or_else(|| scanned_duration(bytes))
            .map(|d| d.as_secs_f64())
    } else {
        None
    };
    let chain = DeclickSource::new(AnalyserSource::new(
        EffectsSource::new(
            EqSource::new(
                PitchSource::new(GainSource::new(source, normalization_gain), sound.pitch),
                sound.eq,
            ),
            sound.effects,
        ),
        analyser,
    ));
    Ok((chain, duration))
}

#[allow(clippy::too_many_arguments)]
pub fn create_player(
    bytes: &Bytes,
    mixer: &Mixer,
    format: OutputFormat,
    speed_bits: Arc<AtomicU64>,
    volume: f32,
    normalization_gain: f32,
    start_paused: bool,
    sound: Sound,
    analyser: Arc<AnalyserBuffer>,
    start_at: StartAt,
    with_duration: bool,
    mut tracker: Option<SourceTracker>,
) -> Result<BuiltPlayer, Error> {
    let (mut chain, duration) = build_chain(
        bytes,
        normalization_gain,
        sound.clone(),
        analyser.clone(),
        with_duration,
    )?;
    let seeked = match start_at {
        StartAt::Zero => false,
        StartAt::Required(pos) if pos.is_zero() => false,
        StartAt::BestEffort(pos) if pos.is_zero() => false,
        StartAt::Required(pos) => {
            chain.try_seek(pos).map_err(|error| Error::Seek {
                position: pos.as_secs_f64(),
                message: error.to_string(),
            })?;
            if let Some(t) = tracker.as_mut() {
                t.start_secs = pos.as_secs_f64();
            }
            true
        }
        StartAt::BestEffort(pos) => match chain.try_seek(pos) {
            Ok(()) => {
                if let Some(t) = tracker.as_mut() {
                    t.start_secs = pos.as_secs_f64();
                }
                true
            }
            Err(_) => {
                chain = build_chain(bytes, normalization_gain, sound, analyser, false)?.0;
                false
            }
        },
    };

    let resampled = ResampleSource::new(chain, format, speed_bits, tracker);
    let (player, output) = Player::new();
    let (seek_source, guarded, seek) = SeekSource::wrap(resampled, output);
    mixer.add(guarded);
    player.set_volume(volume);
    if start_paused {
        player.pause();
    }
    player.append(seek_source);

    Ok(BuiltPlayer {
        player,
        seek,
        duration,
        seeked,
    })
}

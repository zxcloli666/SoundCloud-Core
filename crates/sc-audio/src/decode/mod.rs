mod cache;
mod input;
mod mpeg;
mod normalization;
mod opus;
mod player;

use std::io::Cursor;
use std::sync::Arc;

use rodio::decoder::DecoderError;
use rodio::{Decoder, Source};

use crate::error::Error;
use mpeg::is_mpeg_audio;
use opus::OpusSource;

pub use cache::AnalysisCache;
pub use input::Input;
pub use normalization::resolve_gain;
pub use opus::is_ogg_opus;
pub use player::create_player;

pub type Bytes = Arc<[u8]>;

fn open_decoder(bytes: &Bytes) -> Result<Decoder<Cursor<Bytes>>, DecoderError> {
    let builder = Decoder::builder().with_data(Cursor::new(bytes.clone()));
    let builder = if is_mpeg_audio(bytes) {
        builder.with_seekable(true)
    } else {
        builder.with_byte_len(bytes.len() as u64)
    };
    builder
        .build()
        .or_else(|_| Decoder::new(Cursor::new(bytes.clone())))
}

pub fn open_source(bytes: &Bytes) -> Result<Box<dyn Source + Send>, Error> {
    if !is_ogg_opus(bytes)
        && let Ok(decoder) = open_decoder(bytes)
    {
        return Ok(Box::new(decoder));
    }
    let source = OpusSource::new(bytes.clone()).map_err(Error::Decode)?;
    Ok(Box::new(source))
}

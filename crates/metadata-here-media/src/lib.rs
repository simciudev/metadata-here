//! Format handlers for audio and video containers: MP3, FLAC, Ogg, WAV,
//! ISO base media (MP4, MOV, M4A) and Matroska (MKV, WebM).

use std::sync::Arc;

use metadata_here_core::FormatHandler;

mod ape;
mod bmff;
mod ebml;
mod embedded;
mod flac;
mod id3;
mod id3v1;
mod lyrics3;
mod mkv;
mod mp3;
mod ogg;
mod patch;
mod read;
mod remux;
mod text;
mod time;
mod vorbis;
mod wav;

pub use bmff::IsoBmffHandler;
pub use flac::FlacHandler;
pub use mkv::MatroskaHandler;
pub use mp3::Mp3Handler;
pub use ogg::OggHandler;
pub use wav::WavHandler;

/// Every media handler in this crate.
pub fn handlers() -> Vec<Arc<dyn FormatHandler>> {
    vec![
        Arc::new(Mp3Handler),
        Arc::new(FlacHandler),
        Arc::new(OggHandler),
        Arc::new(WavHandler),
        Arc::new(IsoBmffHandler),
        Arc::new(MatroskaHandler),
    ]
}

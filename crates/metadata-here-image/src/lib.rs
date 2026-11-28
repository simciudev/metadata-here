//! Format handlers for JPEG, PNG, WebP, GIF and TIFF images.

use std::sync::Arc;

use metadata_here_core::FormatHandler;

mod bytes;
mod c2pa;
mod exif;
mod gif;
mod icc;
mod ifd;
mod iptc;
mod jpeg;
mod png;
mod tiff;
mod webp;
mod xmp;

#[cfg(test)]
mod fixtures;

pub use gif::GifHandler;
pub use jpeg::JpegHandler;
pub use png::PngHandler;
pub use tiff::TiffHandler;
pub use webp::WebpHandler;

/// Every image handler this crate provides, ready to register on an engine.
pub fn handlers() -> Vec<Arc<dyn FormatHandler>> {
    vec![Arc::new(JpegHandler), Arc::new(PngHandler), Arc::new(WebpHandler), Arc::new(GifHandler), Arc::new(TiffHandler)]
}

//! metadata handlers for PDF, Office Open XML and OpenDocument files.

mod jpeg;
mod odf;
mod ooxml;
mod pdf;

use std::sync::Arc;

use metadata_here_core::FormatHandler;

pub use odf::OdfHandler;
pub use ooxml::OoxmlHandler;
pub use pdf::PdfHandler;

/// Every document handler this crate provides.
pub fn handlers() -> Vec<Arc<dyn FormatHandler>> {
    vec![Arc::new(PdfHandler), Arc::new(OoxmlHandler), Arc::new(OdfHandler)]
}

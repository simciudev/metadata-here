//! PDF documents: document info, XMP, app data, thumbnails, attachments,
//! scripts, annotation authors and earlier revisions.

mod clean;
mod inspect;
mod objects;

use std::io::Write;

use lopdf::Document;
use memchr::memmem;
use metadata_here_core::{Entry, Error, FileFormat, FormatHandler, Input, Result, SanitizeOptions, Sanitized};

/// Reads and cleans PDF files with lopdf.
pub struct PdfHandler;

impl FormatHandler for PdfHandler {
    fn name(&self) -> &'static str {
        "pdf"
    }

    fn formats(&self) -> &'static [FileFormat] {
        &[FileFormat::Pdf]
    }

    fn inspect(&self, input: &Input<'_>) -> Result<Vec<Entry>> {
        let document = load(input.bytes)?;
        Ok(inspect::entries(&document, input.bytes))
    }

    fn sanitize(&self, input: &Input<'_>, out: &mut dyn Write, _options: &SanitizeOptions) -> Result<Sanitized> {
        clean::sanitize(load(input.bytes)?, out)
    }
}

fn load(bytes: &[u8]) -> Result<Document> {
    let document = match Document::load_mem(bytes) {
        Ok(document) => document,
        Err(_) if memmem::find(bytes, b"/Encrypt").is_some() => return Err(Error::Encrypted(FileFormat::Pdf)),
        Err(error) => return Err(Error::malformed(FileFormat::Pdf, error)),
    };
    if document.trailer.has(b"Encrypt") {
        return Err(Error::Encrypted(FileFormat::Pdf));
    }
    if let Err(error) = document.catalog() {
        return Err(Error::malformed(FileFormat::Pdf, error));
    }
    Ok(document)
}

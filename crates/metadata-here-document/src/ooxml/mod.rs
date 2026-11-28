//! Office Open XML documents: DOCX, XLSX and PPTX.

mod clean;
mod package;
mod policy;
mod props;
mod report;
pub(crate) mod xml;

use std::io::Write;

use metadata_here_core::{Entry, FileFormat, FormatHandler, Input, Result, SanitizeOptions, Sanitized};

/// Reads and cleans Office Open XML files.
pub struct OoxmlHandler;

impl FormatHandler for OoxmlHandler {
    fn name(&self) -> &'static str {
        "ooxml"
    }

    fn formats(&self) -> &'static [FileFormat] {
        &[FileFormat::Docx, FileFormat::Xlsx, FileFormat::Pptx]
    }

    fn inspect(&self, input: &Input<'_>) -> Result<Vec<Entry>> {
        report::entries(input)
    }

    fn sanitize(&self, input: &Input<'_>, out: &mut dyn Write, _options: &SanitizeOptions) -> Result<Sanitized> {
        clean::sanitize(input, out)
    }
}

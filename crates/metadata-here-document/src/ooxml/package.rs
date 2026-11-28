//! The zip container of an Office document.

use std::collections::HashSet;
use std::io::Cursor;

use metadata_here_core::{Error, FileFormat, Result};
use zip::ZipArchive;

use super::xml::{self, XmlResult};

pub(crate) type Archive<'a> = ZipArchive<Cursor<&'a [u8]>>;

pub(crate) fn open(bytes: &[u8], format: FileFormat) -> Result<Archive<'_>> {
    ZipArchive::new(Cursor::new(bytes)).map_err(|error| Error::malformed(format, error))
}

pub(crate) fn names(archive: &mut Archive<'_>, format: FileFormat) -> Result<Vec<String>> {
    (0..archive.len())
        .map(|index| archive.by_index(index).map(|entry| entry.name().to_string()).map_err(|error| Error::malformed(format, error)))
        .collect()
}

/// True for the parts that only carry someone's metadata.
pub(crate) fn is_metadata(part: &str) -> bool {
    part == "docProps/custom.xml" || is_thumbnail(part)
}

pub(crate) fn is_thumbnail(part: &str) -> bool {
    part.starts_with("docProps/thumbnail.")
}

/// True for images stored inside the document, which keep their own metadata.
pub(crate) fn is_image(part: &str) -> bool {
    let lower = part.to_ascii_lowercase();
    ["word/media/", "xl/media/", "ppt/media/"].iter().any(|folder| lower.starts_with(folder))
        && ["jpg", "jpeg", "tif", "tiff"].iter().any(|extension| lower.ends_with(&format!(".{extension}")))
}

pub(crate) fn is_embedded_object(part: &str) -> bool {
    part.contains("/embeddings/")
}

pub(crate) fn is_macro(part: &str) -> bool {
    part.eq_ignore_ascii_case("word/vbaProject.bin") || part.eq_ignore_ascii_case("xl/vbaProject.bin")
}

/// Rewrites the content types part so it no longer declares removed parts.
pub(crate) fn fix_content_types(part: &[u8], removed: &HashSet<String>) -> XmlResult<Vec<u8>> {
    xml::drop_elements(part, b"Override", &mut |attributes| {
        xml::attribute(attributes, b"PartName").is_some_and(|name| removed.contains(name.trim_start_matches('/')))
    })
}

/// Rewrites the package relationships so they no longer point at removed parts.
pub(crate) fn fix_relationships(part: &[u8], removed: &HashSet<String>) -> XmlResult<Vec<u8>> {
    xml::drop_elements(part, b"Relationship", &mut |attributes| {
        xml::attribute(attributes, b"Target").is_some_and(|target| removed.contains(target.trim_start_matches('/')))
    })
}

//! What an Office document records about its authors and its history.

use std::io::Read;

use metadata_here_core::{Category, Entry, Error, FileFormat, Input, Result};
use zip::DateTime;

use super::{package, policy, props};

const THUMBNAIL_SOURCE: &str = "OOXML-thumbnail";
const IMAGE_SOURCE: &str = "OOXML-media";

pub(crate) fn entries(input: &Input<'_>) -> Result<Vec<Entry>> {
    let format = input.format;
    let mut archive = package::open(input.bytes, format)?;
    let count = archive.len();
    let mut entries = Vec::new();
    let mut session_ids = 0;
    let mut timestamps = 0;

    for index in 0..count {
        let mut entry = archive.by_index(index).map_err(|error| Error::malformed(format, error))?;
        let name = entry.name().to_string();
        if !entry.is_dir() && entry.last_modified() != Some(DateTime::default()) {
            timestamps += 1;
        }
        let size = entry.size();
        match name.as_str() {
            "docProps/core.xml" => entries.extend(props::core(&part_bytes(&mut entry, size, &name, format)?, format)?),
            "docProps/app.xml" => entries.extend(props::app(&part_bytes(&mut entry, size, &name, format)?, format)?),
            "docProps/custom.xml" => entries.extend(props::custom(&part_bytes(&mut entry, size, &name, format)?, format)?),
            other if package::is_thumbnail(other) => {
                entries.push(Entry::binary(THUMBNAIL_SOURCE, other, usize::try_from(size).unwrap_or(0)));
            }
            other => {
                if let Some(policy) = policy::for_part(other) {
                    let outcome = policy::apply(policy, &part_bytes(&mut entry, size, &name, format)?)
                        .map_err(|error| Error::malformed(format, error))?
                        .1;
                    session_ids += outcome.session_ids;
                    entries.extend(
                        outcome
                            .findings
                            .into_iter()
                            .map(|finding| Entry::new(policy.source, finding.name, finding.value).with_category(finding.category)),
                    );
                } else if package::is_image(other) {
                    let mut head = Vec::new();
                    entry.take(crate::jpeg::HEADER_LIMIT as u64).read_to_end(&mut head)?;
                    if crate::jpeg::has_metadata(&head) {
                        entries.push(image(other));
                    }
                }
            }
        }
    }

    if session_ids > 0 {
        entries.push(Entry::new("OOXML-revisions", "w:rsid", format!("{session_ids} session ids")).with_category(Category::Other));
    }
    if timestamps > 0 {
        entries.push(Entry::new("OOXML-package", "PartTimestamps", format!("{timestamps} parts")).with_category(Category::Time));
    }
    Ok(entries)
}

/// An image the handler keeps as it is because it is document content.
fn image(part: &str) -> Entry {
    Entry::new(IMAGE_SOURCE, part, "EXIF or XMP metadata inside a document image").with_category(Category::Device)
}

/// Reads all of a part, naming it when the zip data is corrupt.
pub(crate) fn part_bytes(entry: &mut impl Read, size: u64, name: &str, format: FileFormat) -> Result<Vec<u8>> {
    let mut bytes = Vec::with_capacity(usize::try_from(size).unwrap_or(0));
    entry.read_to_end(&mut bytes).map_err(|error| Error::malformed(format, format!("{name} could not be read: {error}")))?;
    Ok(bytes)
}

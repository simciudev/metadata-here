//! Writes an Office document without its metadata, copying the rest untouched.

use std::collections::HashSet;
use std::io::{Cursor, Write};

use metadata_here_core::{Error, FileFormat, Input, Result, Sanitized};
use zip::write::{SimpleFileOptions, ZipWriter};
use zip::{CompressionMethod, DateTime};

use super::report::part_bytes;
use super::{package, policy, props};

pub(crate) fn sanitize(input: &Input<'_>, out: &mut dyn Write) -> Result<Sanitized> {
    let format = input.format;
    let mut archive = package::open(input.bytes, format)?;
    let names = package::names(&mut archive, format)?;
    let removed: HashSet<String> = names.iter().filter(|name| package::is_metadata(name)).cloned().collect();
    let mut notes = notes(&names);
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));

    for (index, name) in names.iter().enumerate() {
        if removed.contains(name) {
            continue;
        }
        let mut entry = archive.by_index(index).map_err(|error| Error::malformed(format, error))?;
        let size = entry.size();
        match name.as_str() {
            "docProps/core.xml" => write_part(&mut writer, name, props::CORE_XML, format)?,
            "docProps/app.xml" => write_part(&mut writer, name, props::APP_XML, format)?,
            "[Content_Types].xml" if !removed.is_empty() => {
                let fixed = package::fix_content_types(&part_bytes(&mut entry, size, name, format)?, &removed);
                write_part(&mut writer, name, &fixed.map_err(|error| Error::malformed(format, error))?, format)?;
            }
            "_rels/.rels" if !removed.is_empty() => {
                let fixed = package::fix_relationships(&part_bytes(&mut entry, size, name, format)?, &removed);
                write_part(&mut writer, name, &fixed.map_err(|error| Error::malformed(format, error))?, format)?;
            }
            other => match policy::for_part(other) {
                Some(policy) => {
                    let part = part_bytes(&mut entry, size, name, format)?;
                    let (rewritten, outcome) = policy::apply(policy, &part).map_err(|error| Error::malformed(format, error))?;
                    if outcome.findings.iter().any(|finding| finding.name == "Relationship@Target") {
                        notes.push("Links to files on this computer were cleared, so they no longer open anything".into());
                    }
                    write_part(&mut writer, name, if outcome.is_clean() { &part } else { &rewritten }, format)?;
                }
                None => copy(&mut writer, entry, format)?,
            },
        }
    }

    let finished = writer.finish().map_err(|error| Error::malformed(format, error))?;
    out.write_all(finished.get_ref())?;
    Ok(Sanitized { notes, ..Default::default() })
}

fn notes(names: &[String]) -> Vec<String> {
    let mut notes = Vec::new();
    if names.iter().any(|name| package::is_embedded_object(name)) {
        notes.push("Embedded objects were kept, so any metadata inside them was not removed".into());
    }
    if names.iter().any(|name| package::is_macro(name)) {
        notes.push("Macros were kept: a VBA project can carry author names".into());
    }
    if names.iter().any(|name| package::is_image(name)) {
        notes.push("Images inside the document were kept as they are, with their own metadata".into());
    }
    notes
}

fn write_part(writer: &mut ZipWriter<Cursor<Vec<u8>>>, name: &str, bytes: &[u8], format: FileFormat) -> Result<()> {
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    writer.start_file(name, options).map_err(|error| Error::malformed(format, error))?;
    writer.write_all(bytes)?;
    Ok(())
}

/// Copies a part without recompressing it, with a fixed timestamp.
fn copy<R: std::io::Read>(writer: &mut ZipWriter<Cursor<Vec<u8>>>, entry: zip::read::ZipFile<'_, R>, format: FileFormat) -> Result<()> {
    writer.raw_copy_file_touch(entry, DateTime::default(), None).map_err(|error| Error::malformed(format, error))
}

//! OpenDocument files: ODT, ODS and ODP (and their templates).
//!
//! A package is a zip whose first entry is a stored `mimetype`. What it records about people
//! lives in `meta.xml` (author, dates, generator, user-defined fields, the template's path),
//! in `content.xml` (tracked changes and comments carry an author and a date), in
//! `settings.xml` (the printer) and in `Thumbnails/` (a picture of the first page).
//!
//! The XML prefixes `dc:`, `meta:`, `text:`, `office:` and `config:` are fixed by the
//! standard's examples and used by every producer in practice, so parts are matched by them.

use std::collections::HashSet;
use std::io::{Cursor, Read, Write};

use metadata_here_core::{Category, Entry, Error, FileFormat, FormatHandler, Input, Result, SanitizeOptions, Sanitized};
use quick_xml::Reader;
use quick_xml::events::Event;
use zip::write::{SimpleFileOptions, ZipWriter};
use zip::{CompressionMethod, DateTime, ZipArchive};

use crate::ooxml::xml::{self, Attributes, Editor};

const META_SOURCE: &str = "ODF-meta";
const REVISIONS_SOURCE: &str = "ODF-revisions";
const PRINTER_SOURCE: &str = "ODF-printer";
const THUMBNAIL_SOURCE: &str = "ODF-thumbnail";
const IMAGE_SOURCE: &str = "ODF-media";

/// What a comment or tracked change says about its author, and what replaces it.
const AUTHOR: &str = "Author";
const INITIALS: &str = "A";
const EPOCH: &str = "1970-01-01T00:00:00";

/// Fields of `meta.xml`, by local element name.
const META_FIELDS: &[(&str, Category)] = &[
    ("initial-creator", Category::Author),
    ("creator", Category::Author),
    ("printed-by", Category::Author),
    ("creation-date", Category::Time),
    ("date", Category::Time),
    ("print-date", Category::Time),
    ("editing-duration", Category::Time),
    ("editing-cycles", Category::Time),
    ("generator", Category::Software),
    ("title", Category::Description),
    ("subject", Category::Description),
    ("description", Category::Description),
    ("keyword", Category::Description),
    ("language", Category::Other),
];

/// An empty, valid `meta.xml`.
const EMPTY_META: &[u8] = br#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-meta xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:xlink="http://www.w3.org/1999/xlink" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:meta="urn:oasis:names:tc:opendocument:xmlns:meta:1.0" office:version="1.2"><office:meta/></office:document-meta>"#;

/// Reads and cleans OpenDocument files.
pub struct OdfHandler;

impl FormatHandler for OdfHandler {
    fn name(&self) -> &'static str {
        "odf"
    }

    fn formats(&self) -> &'static [FileFormat] {
        &[FileFormat::Odt, FileFormat::Ods, FileFormat::Odp]
    }

    fn inspect(&self, input: &Input<'_>) -> Result<Vec<Entry>> {
        let format = input.format;
        let mut archive = open(input.bytes, format)?;
        let mut entries = Vec::new();
        let mut timestamps = 0;

        for index in 0..archive.len() {
            let mut entry = archive.by_index(index).map_err(|error| Error::malformed(format, error))?;
            let name = entry.name().to_string();
            if !entry.is_dir() && entry.last_modified() != Some(DateTime::default()) {
                timestamps += 1;
            }
            let size = entry.size();
            match name.as_str() {
                "meta.xml" => entries.extend(meta_entries(&read(&mut entry, size, &name, format)?, format)?),
                "content.xml" => {
                    let mut editor = RevisionEditor::default();
                    xml::rewrite(&read(&mut entry, size, &name, format)?, &mut editor).map_err(|error| Error::malformed(format, error))?;
                    entries
                        .extend(editor.found.into_iter().map(|f| Entry::new(REVISIONS_SOURCE, f.name, f.value).with_category(f.category)));
                }
                "settings.xml" => {
                    let mut editor = PrinterEditor::default();
                    xml::rewrite(&read(&mut entry, size, &name, format)?, &mut editor).map_err(|error| Error::malformed(format, error))?;
                    entries.extend(editor.found.into_iter().map(|f| Entry::new(PRINTER_SOURCE, f.name, f.value).with_category(f.category)));
                }
                other if is_thumbnail(other) && !entry.is_dir() => {
                    entries.push(
                        Entry::binary(THUMBNAIL_SOURCE, other, usize::try_from(size).unwrap_or(0)).with_category(Category::Thumbnail),
                    );
                }
                other if is_image(other) => {
                    let mut head = Vec::new();
                    entry.take(crate::jpeg::HEADER_LIMIT as u64).read_to_end(&mut head)?;
                    if crate::jpeg::has_metadata(&head) {
                        entries.push(
                            Entry::new(IMAGE_SOURCE, other, "EXIF or XMP metadata inside a document image").with_category(Category::Device),
                        );
                    }
                }
                _ => {}
            }
        }
        if timestamps > 0 {
            entries.push(Entry::new("ODF-package", "PartTimestamps", format!("{timestamps} parts")).with_category(Category::Time));
        }
        Ok(entries)
    }

    fn sanitize(&self, input: &Input<'_>, out: &mut dyn Write, _options: &SanitizeOptions) -> Result<Sanitized> {
        let format = input.format;
        let mut archive = open(input.bytes, format)?;
        let names: Vec<String> = (0..archive.len())
            .map(|index| archive.by_index(index).map(|entry| entry.name().to_string()).map_err(|error| Error::malformed(format, error)))
            .collect::<Result<_>>()?;
        let removed: HashSet<String> = names.iter().filter(|name| is_thumbnail(name)).cloned().collect();
        let mut notes = notes(&names);
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));

        for (index, name) in names.iter().enumerate() {
            if removed.contains(name) {
                continue;
            }
            let mut entry = archive.by_index(index).map_err(|error| Error::malformed(format, error))?;
            let size = entry.size();
            match name.as_str() {
                "meta.xml" => write_part(&mut writer, name, EMPTY_META, format)?,
                "META-INF/manifest.xml" if !removed.is_empty() => {
                    let part = read(&mut entry, size, name, format)?;
                    let fixed = xml::drop_elements(&part, b"file-entry", &mut |attributes| {
                        xml::attribute(attributes, b"manifest:full-path").is_some_and(|path| removed.contains(&path))
                    });
                    write_part(&mut writer, name, &fixed.map_err(|error| Error::malformed(format, error))?, format)?;
                }
                "content.xml" => {
                    let part = read(&mut entry, size, name, format)?;
                    let mut editor = RevisionEditor::default();
                    let rewritten = xml::rewrite(&part, &mut editor).map_err(|error| Error::malformed(format, error))?;
                    write_part(&mut writer, name, if editor.found.is_empty() { &part } else { &rewritten }, format)?;
                }
                "settings.xml" => {
                    let part = read(&mut entry, size, name, format)?;
                    let mut editor = PrinterEditor::default();
                    let rewritten = xml::rewrite(&part, &mut editor).map_err(|error| Error::malformed(format, error))?;
                    write_part(&mut writer, name, if editor.found.is_empty() { &part } else { &rewritten }, format)?;
                }
                // Everything else, `mimetype` included, is copied as it is: stored parts stay stored,
                // so the package keeps its required shape and its order.
                _ => writer.raw_copy_file_touch(entry, DateTime::default(), None).map_err(|error| Error::malformed(format, error))?,
            }
        }
        let finished = writer.finish().map_err(|error| Error::malformed(format, error))?;
        out.write_all(finished.get_ref())?;
        notes.dedup();
        Ok(Sanitized { notes, ..Default::default() })
    }
}

struct Finding {
    name: String,
    value: String,
    category: Category,
}

/// Blanks the author, date and initials of tracked changes and comments in `content.xml`.
#[derive(Default)]
struct RevisionEditor {
    found: Vec<Finding>,
}

impl Editor for RevisionEditor {
    fn start(&mut self, _element: &[u8], _attributes: &mut Attributes) -> bool {
        true
    }

    fn text(&mut self, element: &[u8], value: &[u8]) -> Option<String> {
        let (replacement, category) = match element {
            b"dc:creator" => (AUTHOR, Category::Author),
            b"dc:date" => (EPOCH, Category::Time),
            b"meta:creator-initials" => (INITIALS, Category::Author),
            _ => return None,
        };
        let current = String::from_utf8_lossy(value);
        if current.trim() == replacement || current.trim().is_empty() {
            return None;
        }
        self.found.push(Finding { name: String::from_utf8_lossy(element).into_owned(), value: current.trim().to_string(), category });
        Some(replacement.to_string())
    }
}

/// Blanks the printer name and its setup blob in `settings.xml`.
#[derive(Default)]
struct PrinterEditor {
    found: Vec<Finding>,
    /// The `config:name` of the config item whose text comes next, when it is a printer one.
    pending: Option<String>,
}

impl Editor for PrinterEditor {
    fn start(&mut self, element: &[u8], attributes: &mut Attributes) -> bool {
        if element == b"config:config-item" {
            self.pending =
                xml::attribute(attributes, b"config:name").filter(|name| matches!(name.as_str(), "PrinterName" | "PrinterSetup"));
        }
        true
    }

    fn text(&mut self, element: &[u8], value: &[u8]) -> Option<String> {
        if element != b"config:config-item" {
            return None;
        }
        let name = self.pending.take()?;
        let current = String::from_utf8_lossy(value);
        if current.trim().is_empty() {
            return None;
        }
        // A setup blob is long and meaningless to read; say what it is, not what it holds.
        let shown =
            if name == "PrinterSetup" { format!("printer settings, {} characters", current.len()) } else { current.trim().to_string() };
        self.found.push(Finding { name: format!("config:{name}"), value: shown, category: Category::Device });
        Some(String::new())
    }
}

fn meta_entries(part: &[u8], format: FileFormat) -> Result<Vec<Entry>> {
    let mut reader = Reader::from_reader(part);
    reader.config_mut().trim_text(true);
    let mut stack: Vec<String> = Vec::new();
    let mut user_defined: Option<String> = None;
    let mut entries = Vec::new();
    let mut buffer = Vec::new();
    loop {
        match reader.read_event_into(&mut buffer) {
            Ok(event @ (Event::Start(_) | Event::Empty(_))) => {
                let is_start = matches!(event, Event::Start(_));
                let (Event::Start(element) | Event::Empty(element)) = event else { continue };
                let name = String::from_utf8_lossy(element.name().as_ref()).into_owned();
                let attributes: Attributes =
                    element.attributes().flatten().map(|a| (a.key.as_ref().to_vec(), a.value.as_ref().to_vec())).collect();
                match name.as_str() {
                    "meta:user-defined" => user_defined = xml::attribute(&attributes, b"meta:name"),
                    // The template's location is a path on someone's computer.
                    "meta:template" => {
                        if let Some(link) = xml::attribute(&attributes, b"xlink:href").filter(|link| !link.trim().is_empty()) {
                            entries.push(Entry::new(META_SOURCE, name.clone(), link).with_category(Category::Author));
                        }
                    }
                    _ => {}
                }
                if is_start {
                    stack.push(name);
                }
            }
            Ok(Event::End(_)) => {
                stack.pop();
            }
            Ok(Event::Text(value)) => {
                let Some(name) = stack.last() else { continue };
                let value = value.unescape().unwrap_or_default();
                let value = value.trim();
                if value.is_empty() {
                    continue;
                }
                if name == "meta:user-defined" {
                    if let Some(field) = user_defined.take() {
                        let category = metadata_here_core::classify(META_SOURCE, &field);
                        entries.push(Entry::new(META_SOURCE, field, value).with_category(category));
                    }
                    continue;
                }
                let local = xml::local_name(name.as_bytes());
                if let Some((_, category)) = META_FIELDS.iter().find(|(field, _)| local == field.as_bytes()) {
                    entries.push(Entry::new(META_SOURCE, name.clone(), value).with_category(*category));
                }
            }
            Ok(Event::Eof) => break,
            Err(error) => return Err(Error::malformed(format, error)),
            _ => {}
        }
        buffer.clear();
    }
    Ok(entries)
}

fn open(bytes: &[u8], format: FileFormat) -> Result<ZipArchive<Cursor<&[u8]>>> {
    ZipArchive::new(Cursor::new(bytes)).map_err(|error| Error::malformed(format, error))
}

fn read(entry: &mut impl Read, size: u64, name: &str, format: FileFormat) -> Result<Vec<u8>> {
    let mut bytes = Vec::with_capacity(usize::try_from(size).unwrap_or(0));
    entry.read_to_end(&mut bytes).map_err(|error| Error::malformed(format, format!("{name} could not be read: {error}")))?;
    Ok(bytes)
}

fn write_part(writer: &mut ZipWriter<Cursor<Vec<u8>>>, name: &str, bytes: &[u8], format: FileFormat) -> Result<()> {
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    writer.start_file(name, options).map_err(|error| Error::malformed(format, error))?;
    writer.write_all(bytes)?;
    Ok(())
}

fn is_thumbnail(part: &str) -> bool {
    part.starts_with("Thumbnails/")
}

/// Images stored in the document keep their own metadata.
fn is_image(part: &str) -> bool {
    let lower = part.to_ascii_lowercase();
    lower.starts_with("pictures/") && [".jpg", ".jpeg", ".tif", ".tiff"].iter().any(|extension| lower.ends_with(extension))
}

fn notes(names: &[String]) -> Vec<String> {
    let mut notes = Vec::new();
    if names.iter().any(|name| name.starts_with("Object ") || name.starts_with("Objects/")) {
        notes.push("Embedded objects were kept, so any metadata inside them was not removed".into());
    }
    if names.iter().any(|name| name.starts_with("Basic/") || name.starts_with("Scripts/")) {
        notes.push("Macros were kept: a script can carry author names".into());
    }
    if names.iter().any(|name| is_image(name)) {
        notes.push("Images inside the document were kept as they are, with their own metadata".into());
    }
    notes
}

//! Fixtures and checks for the OpenDocument handler.

use std::io::{Cursor, Read, Write};
use std::path::Path;
use std::sync::OnceLock;

use metadata_here_core::{Category, Entry, ExternalTools, FileFormat, FormatHandler, Input, SanitizeOptions, Sanitized};
use metadata_here_document::OdfHandler;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

const MIME: &str = "application/vnd.oasis.opendocument.text";

const META: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-meta xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:xlink="http://www.w3.org/1999/xlink" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:meta="urn:oasis:names:tc:opendocument:xmlns:meta:1.0" office:version="1.3"><office:meta><meta:generator>LibreOffice/7.6.2.1$Windows_X86_64</meta:generator><dc:title>Quarterly plan</dc:title><dc:description>Internal budget</dc:description><meta:initial-creator>Ada Lovelace</meta:initial-creator><meta:creation-date>2024-01-02T03:04:05.000000000</meta:creation-date><dc:creator>Grace Hopper</dc:creator><dc:date>2024-02-03T04:05:06.000000000</dc:date><meta:printed-by>Charles Babbage</meta:printed-by><meta:print-date>2024-01-05T00:00:00</meta:print-date><meta:editing-duration>PT42M</meta:editing-duration><meta:editing-cycles>7</meta:editing-cycles><meta:template xlink:type="simple" xlink:href="file:///C:/Users/Ada/Templates/Letter.ott" xlink:title="Letter"/><meta:user-defined meta:name="Client">Analytical Engines</meta:user-defined><meta:document-statistic meta:page-count="1"/></office:meta></office:document-meta>"#;

const CONTENT: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:meta="urn:oasis:names:tc:opendocument:xmlns:meta:1.0"><office:body><office:text><text:tracked-changes><text:changed-region text:id="ct1"><text:insertion><office:change-info><dc:creator>Grace Hopper</dc:creator><dc:date>2024-02-03T04:05:06</dc:date></office:change-info></text:insertion></text:changed-region></text:tracked-changes><text:p>Quarterly plan <text:date style:data-style-name="N1" text:date-value="2024-01-02">02/01/2024</text:date></text:p><text:p><office:annotation><dc:creator>Ada Lovelace</dc:creator><dc:date>2024-01-01T00:00:00</dc:date><meta:creator-initials>AL</meta:creator-initials><text:p>Check this</text:p></office:annotation></text:p></office:text></office:body></office:document-content>"#;

const SETTINGS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-settings xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:config="urn:oasis:names:tc:opendocument:xmlns:config:1.0"><office:settings><config:config-item-set config:name="ooo:configuration-settings"><config:config-item config:name="PrinterName" config:type="string">HP LaserJet Ada-Desk</config:config-item><config:config-item config:name="PrinterSetup" config:type="base64Binary">AAECAwQFBgcICQoLDA0ODw==</config:config-item><config:config-item config:name="ZoomFactor" config:type="short">100</config:config-item></config:config-item-set></office:settings></office:document-settings>"#;

const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0" manifest:version="1.3"><manifest:file-entry manifest:full-path="/" manifest:media-type="application/vnd.oasis.opendocument.text"/><manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/><manifest:file-entry manifest:full-path="meta.xml" manifest:media-type="text/xml"/><manifest:file-entry manifest:full-path="settings.xml" manifest:media-type="text/xml"/><manifest:file-entry manifest:full-path="Thumbnails/thumbnail.png" manifest:media-type="image/png"/></manifest:manifest>"#;

/// A JPEG that is just a header with an EXIF segment.
const EXIF_JPEG: &[u8] = &[0xFF, 0xD8, 0xFF, 0xE1, 0x00, 0x08, b'E', b'x', b'i', b'f', 0, 0, 0xFF, 0xD9];

fn package(parts: &[(&str, &[u8])]) -> Vec<u8> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    // `mimetype` comes first and is stored, as the standard requires.
    writer.start_file("mimetype", SimpleFileOptions::default().compression_method(CompressionMethod::Stored)).unwrap();
    writer.write_all(MIME.as_bytes()).unwrap();
    for (name, bytes) in parts {
        writer.start_file(*name, SimpleFileOptions::default().compression_method(CompressionMethod::Deflated)).unwrap();
        writer.write_all(bytes).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

fn odt() -> Vec<u8> {
    package(&[
        ("content.xml", CONTENT.as_bytes()),
        ("meta.xml", META.as_bytes()),
        ("settings.xml", SETTINGS.as_bytes()),
        ("META-INF/manifest.xml", MANIFEST.as_bytes()),
        ("Thumbnails/thumbnail.png", b"\x89PNG fake thumbnail"),
    ])
}

fn tools() -> &'static ExternalTools {
    static TOOLS: OnceLock<ExternalTools> = OnceLock::new();
    TOOLS.get_or_init(ExternalTools::default)
}

fn input(bytes: &[u8]) -> Input<'_> {
    Input { bytes, path: Path::new("letter.odt"), format: FileFormat::Odt, tools: tools() }
}

fn inspect(bytes: &[u8]) -> Vec<Entry> {
    OdfHandler.inspect(&input(bytes)).unwrap_or_else(|error| panic!("inspect failed: {error}"))
}

fn clean(bytes: &[u8]) -> (Vec<u8>, Sanitized) {
    let mut out = Vec::new();
    let sanitized = OdfHandler.sanitize(&input(bytes), &mut out, &SanitizeOptions::default()).unwrap();
    (out, sanitized)
}

fn find<'a>(entries: &'a [Entry], source: &str, name: &str) -> &'a Entry {
    entries
        .iter()
        .find(|entry| entry.source == source && entry.name == name)
        .unwrap_or_else(|| panic!("no entry {source}:{name}, have {:?}", entries.iter().map(Entry::key).collect::<Vec<_>>()))
}

fn part(bytes: &[u8], name: &str) -> Option<String> {
    let mut archive = ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut entry = archive.by_name(name).ok()?;
    let mut contents = String::new();
    entry.read_to_string(&mut contents).unwrap();
    Some(contents)
}

fn parts(bytes: &[u8]) -> Vec<String> {
    let mut archive = ZipArchive::new(Cursor::new(bytes)).unwrap();
    (0..archive.len()).map(|index| archive.by_index(index).unwrap().name().to_string()).collect()
}

#[test]
fn the_package_is_recognised_by_its_bytes() {
    assert_eq!(FileFormat::sniff(&odt()), Some(FileFormat::Odt));
}

#[test]
fn finds_every_kind_of_opendocument_metadata() {
    let entries = inspect(&odt());

    assert_eq!(find(&entries, "ODF-meta", "meta:initial-creator").value, "Ada Lovelace");
    assert_eq!(find(&entries, "ODF-meta", "meta:initial-creator").category, Category::Author);
    assert_eq!(find(&entries, "ODF-meta", "dc:creator").value, "Grace Hopper");
    assert_eq!(find(&entries, "ODF-meta", "meta:printed-by").category, Category::Author);
    assert_eq!(find(&entries, "ODF-meta", "meta:creation-date").category, Category::Time);
    assert_eq!(find(&entries, "ODF-meta", "dc:date").category, Category::Time);
    assert_eq!(find(&entries, "ODF-meta", "meta:print-date").category, Category::Time);
    assert_eq!(find(&entries, "ODF-meta", "meta:editing-duration").category, Category::Time);
    assert_eq!(find(&entries, "ODF-meta", "meta:generator").category, Category::Software);
    assert_eq!(find(&entries, "ODF-meta", "dc:title").category, Category::Description);
    assert_eq!(find(&entries, "ODF-meta", "dc:description").value, "Internal budget");
    assert_eq!(find(&entries, "ODF-meta", "Client").value, "Analytical Engines");
    assert!(find(&entries, "ODF-meta", "meta:template").value.contains("Letter.ott"));
    assert_eq!(find(&entries, "ODF-thumbnail", "Thumbnails/thumbnail.png").category, Category::Thumbnail);

    // Both the tracked change and the comment are found, so there are two of each.
    let creators: Vec<_> =
        entries.iter().filter(|e| e.source == "ODF-revisions" && e.name == "dc:creator").map(|e| e.value.as_str()).collect();
    assert_eq!(creators, ["Grace Hopper", "Ada Lovelace"]);
    assert_eq!(find(&entries, "ODF-revisions", "meta:creator-initials").value, "AL");
    assert_eq!(find(&entries, "ODF-revisions", "dc:date").category, Category::Time);
    assert_eq!(find(&entries, "ODF-printer", "config:PrinterName").value, "HP LaserJet Ada-Desk");
    assert!(find(&entries, "ODF-printer", "config:PrinterSetup").value.starts_with("printer settings"));
    assert!(entries.iter().all(|e| e.source != "ODF-printer" || e.category == Category::Device));
}

#[test]
fn cleaning_leaves_a_valid_package_without_metadata() {
    let (cleaned, sanitized) = clean(&odt());
    let after = inspect(&cleaned);
    assert!(after.is_empty(), "still reported: {:?}", after.iter().map(Entry::key).collect::<Vec<_>>());
    assert!(sanitized.notes.is_empty(), "{:?}", sanitized.notes);

    // The package keeps the shape the standard requires.
    let names = parts(&cleaned);
    assert_eq!(names[0], "mimetype");
    let mut archive = ZipArchive::new(Cursor::new(&cleaned)).unwrap();
    assert_eq!(archive.by_index(0).unwrap().compression(), CompressionMethod::Stored);
    assert_eq!(part(&cleaned, "mimetype").unwrap(), MIME);
    assert_eq!(FileFormat::sniff(&cleaned), Some(FileFormat::Odt));

    // The thumbnail is gone from the package and from the manifest.
    assert!(!names.iter().any(|name| name.starts_with("Thumbnails/")));
    let manifest = part(&cleaned, "META-INF/manifest.xml").unwrap();
    assert!(!manifest.contains("Thumbnails"));
    assert!(manifest.contains(r#"manifest:full-path="content.xml""#));

    // meta.xml is an empty but valid document.
    let meta = part(&cleaned, "meta.xml").unwrap();
    assert!(meta.contains("office:document-meta"));
    assert!(!meta.contains("Ada") && !meta.contains("LibreOffice") && !meta.contains("Letter"));
}

#[test]
fn the_text_and_its_date_fields_survive() {
    let (cleaned, _) = clean(&odt());
    let content = part(&cleaned, "content.xml").unwrap();

    assert!(content.contains("Quarterly plan"));
    assert!(content.contains("Check this"));
    // A date field is document content, not metadata: it must not be touched.
    assert!(content.contains(r#"<text:date style:data-style-name="N1" text:date-value="2024-01-02">02/01/2024</text:date>"#), "{content}");
    assert!(!content.contains("Ada Lovelace") && !content.contains("Grace Hopper"));
    assert!(content.contains("<dc:creator>Author</dc:creator>"));
    assert!(content.contains("<dc:date>1970-01-01T00:00:00</dc:date>"));
    assert!(content.contains("<meta:creator-initials>A</meta:creator-initials>"));
}

#[test]
fn only_the_printer_settings_are_blanked() {
    let (cleaned, _) = clean(&odt());
    let settings = part(&cleaned, "settings.xml").unwrap();
    assert!(!settings.contains("LaserJet") && !settings.contains("AAECAwQF"));
    assert!(settings.contains(r#"config:name="PrinterName""#));
    assert!(
        settings.contains(r#"<config:config-item config:name="ZoomFactor" config:type="short">100</config:config-item>"#),
        "{settings}"
    );
}

#[test]
fn a_package_that_is_already_clean_is_left_as_it_is() {
    let (once, _) = clean(&odt());
    let (twice, _) = clean(&once);
    assert_eq!(part(&once, "content.xml"), part(&twice, "content.xml"));
    assert!(inspect(&twice).is_empty());
}

#[test]
fn images_and_objects_are_kept_and_said_so() {
    let bytes = package(&[
        ("content.xml", b"<office:document-content xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\"/>"),
        ("meta.xml", META.as_bytes()),
        ("Pictures/photo.jpg", EXIF_JPEG),
        ("Object 1/content.xml", b"<x/>"),
    ]);
    let entries = inspect(&bytes);
    assert_eq!(find(&entries, "ODF-media", "Pictures/photo.jpg").category, Category::Device);

    let (cleaned, sanitized) = clean(&bytes);
    assert_eq!(sanitized.notes.len(), 2, "{:?}", sanitized.notes);
    assert!(sanitized.notes.iter().any(|note| note.contains("Embedded objects")));
    assert!(sanitized.notes.iter().any(|note| note.contains("Images inside")));
    // The picture is copied unchanged.
    assert!(parts(&cleaned).contains(&"Pictures/photo.jpg".to_string()));
}

#[test]
fn a_broken_package_is_an_error_not_a_panic() {
    let broken = b"PK\x03\x04 this is not a real zip".to_vec();
    assert!(OdfHandler.inspect(&input(&broken)).is_err());
    let mut out = Vec::new();
    assert!(OdfHandler.sanitize(&input(&broken), &mut out, &SanitizeOptions::default()).is_err());
}

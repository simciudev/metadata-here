//! Fixtures and checks for the PDF handler.

use std::path::Path;

use lopdf::{Dictionary, Document, Object, Stream, StringFormat};
use metadata_here_core::{Category, Entry, Error, ExternalTools, FileFormat, FormatHandler, Input, SanitizeOptions, Sanitized};
use metadata_here_document::PdfHandler;

const XMP: &str = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:xmp="http://ns.adobe.com/xap/1.0/"
    xmp:CreatorTool="Adobe InDesign 19.0"
    Iptc4xmpExt:DigitalSourceType="http://cv.iptc.org/newscodes/digitalsourcetype/trainedAlgorithmicMedia"
    xmlns:Iptc4xmpExt="http://iptc.org/std/Iptc4xmpExt/2008-02-29/">
    <dc:creator><rdf:Seq><rdf:li>Ada Lovelace</rdf:li></rdf:Seq></dc:creator>
  </rdf:Description></rdf:RDF></x:xmpmeta>"#;

fn name(value: &str) -> Object {
    Object::Name(value.as_bytes().to_vec())
}

fn text(value: &str) -> Object {
    Object::String(value.as_bytes().to_vec(), StringFormat::Literal)
}

fn utf16(value: &str) -> Object {
    let mut bytes = vec![0xFE, 0xFF];
    for unit in value.encode_utf16() {
        bytes.extend_from_slice(&unit.to_be_bytes());
    }
    Object::String(bytes, StringFormat::Hexadecimal)
}

fn dict(pairs: &[(&str, Object)]) -> Dictionary {
    let mut dictionary = Dictionary::new();
    for (key, value) in pairs {
        dictionary.set(*key, value.clone());
    }
    dictionary
}

fn rect() -> Object {
    Object::Array(vec![10.into(), 10.into(), 20.into(), 20.into()])
}

struct Fixture {
    bytes: Vec<u8>,
    pages: usize,
}

fn fixture() -> Fixture {
    let mut document = Document::with_version("1.7");
    let pages_id = document.new_object_id();

    let embedded = document.add_object(Stream::new(dict(&[("Type", name("EmbeddedFile"))]), b"attachment bytes".to_vec()));
    let filespec = document.add_object(dict(&[
        ("Type", name("Filespec")),
        ("F", text("notes.txt")),
        ("UF", text("notes.txt")),
        ("EF", Object::Dictionary(dict(&[("F", embedded.into())]))),
    ]));
    let thumbnail = document.add_object(Stream::new(dict(&[("Type", name("XObject"))]), b"\xFF\xD8\xFF\xDBthumbnail".to_vec()));
    let metadata = document.add_object(Stream::new(dict(&[("Type", name("Metadata")), ("Subtype", name("XML"))]), XMP.as_bytes().to_vec()));
    let script = document.add_object(dict(&[
        ("Type", name("Action")),
        ("S", name("JavaScript")),
        ("JS", text("app.alert('hello from the author');")),
    ]));
    let names = document.add_object(dict(&[
        ("EmbeddedFiles", Object::Dictionary(dict(&[("Names", Object::Array(vec![text("notes.txt"), filespec.into()]))]))),
        ("JavaScript", Object::Dictionary(dict(&[("Names", Object::Array(vec![text("hello"), script.into()]))]))),
    ]));
    let comment = document.add_object(dict(&[
        ("Type", name("Annot")),
        ("Subtype", name("Text")),
        ("Rect", rect()),
        ("T", text("Grace Hopper")),
        ("M", text("D:20240203040506Z")),
    ]));
    let attachment = document.add_object(dict(&[
        ("Type", name("Annot")),
        ("Subtype", name("FileAttachment")),
        ("Rect", rect()),
        ("FS", filespec.into()),
    ]));
    let piece = Object::Dictionary(dict(&[(
        "InDesign",
        Object::Dictionary(dict(&[("LastModified", text("D:20240101000000Z")), ("Private", text("cache"))])),
    )]));
    let page = document.add_object(dict(&[
        ("Type", name("Page")),
        ("Parent", pages_id.into()),
        ("MediaBox", Object::Array(vec![0.into(), 0.into(), 595.into(), 842.into()])),
        ("Resources", Object::Dictionary(Dictionary::new())),
        ("Thumb", thumbnail.into()),
        ("PieceInfo", piece),
        ("Annots", Object::Array(vec![comment.into(), attachment.into()])),
    ]));
    document.objects.insert(
        pages_id,
        Object::Dictionary(dict(&[("Type", name("Pages")), ("Kids", Object::Array(vec![page.into()])), ("Count", 1.into())])),
    );

    let catalog = document.add_object(dict(&[
        ("Type", name("Catalog")),
        ("Pages", pages_id.into()),
        ("Metadata", metadata.into()),
        ("Names", names.into()),
        ("OpenAction", script.into()),
    ]));
    document.trailer.set("Root", catalog);

    let info = document.add_object(dict(&[
        ("Author", text("Ada Lovelace")),
        ("Creator", text("Adobe InDesign 19.0")),
        ("Producer", text("Adobe PDF Library 17.0")),
        ("Title", text("Quarterly plan")),
        ("Subject", text("Internal")),
        ("CreationDate", text("D:20240102030405Z")),
        ("Company", utf16("Analytical Engines Ltd")),
    ]));
    document.trailer.set("Info", info);
    document.trailer.set(
        "ID",
        Object::Array(vec![
            Object::String(b"0123456789abcdef".to_vec(), StringFormat::Hexadecimal),
            Object::String(b"fedcba9876543210".to_vec(), StringFormat::Hexadecimal),
        ]),
    );

    let mut bytes = Vec::new();
    document.save_to(&mut bytes).unwrap();
    Fixture { bytes, pages: 1 }
}

/// Appends an incremental update that replaces the document info.
fn append_revision(fixture: &Fixture) -> Vec<u8> {
    let mut bytes = fixture.bytes.clone();
    let loaded = Document::load_mem(&bytes).unwrap();
    let previous = find_startxref(&bytes);
    let id = loaded.max_id + 1;
    let root = loaded.trailer.get(b"Root").unwrap().as_reference().unwrap();

    let info_offset = bytes.len();
    let info = format!("\n{id} 0 obj\n<< /Author (Mallory) /Producer (Second Revision Tool) >>\nendobj\n");
    bytes.extend_from_slice(info.as_bytes());
    let xref_offset = bytes.len();
    let xref = format!(
        "xref\n0 1\n0000000000 65535 f \n{id} 1\n{info_offset:010} 00000 n \ntrailer\n<< /Size {} /Root {} {} R /Info {id} 0 R /Prev {previous} >>\nstartxref\n{xref_offset}\n%%EOF\n",
        id + 1,
        root.0,
        root.1
    );
    bytes.extend_from_slice(xref.as_bytes());
    bytes
}

fn find_startxref(bytes: &[u8]) -> usize {
    let at = memchr_find_last(bytes, b"startxref").expect("a saved PDF has a startxref");
    let rest = String::from_utf8_lossy(&bytes[at + b"startxref".len()..]);
    rest.split_whitespace().next().unwrap().parse().unwrap()
}

fn memchr_find_last(bytes: &[u8], needle: &[u8]) -> Option<usize> {
    bytes.windows(needle.len()).rposition(|window| window == needle)
}

fn inspect(bytes: &[u8]) -> Vec<Entry> {
    let tools = ExternalTools::default();
    let input = Input { bytes, path: Path::new("report.pdf"), format: FileFormat::Pdf, tools: &tools };
    PdfHandler.inspect(&input).unwrap_or_else(|error| panic!("inspect failed: {error}"))
}

fn clean(bytes: &[u8]) -> (Vec<u8>, Sanitized) {
    let tools = ExternalTools::default();
    let input = Input { bytes, path: Path::new("report.pdf"), format: FileFormat::Pdf, tools: &tools };
    let mut out = Vec::new();
    let sanitized = PdfHandler.sanitize(&input, &mut out, &SanitizeOptions::default()).unwrap();
    (out, sanitized)
}

fn find<'a>(entries: &'a [Entry], source: &str, name: &str) -> &'a Entry {
    entries
        .iter()
        .find(|entry| entry.source == source && entry.name == name)
        .unwrap_or_else(|| panic!("no entry {source}:{name}, have {:?}", entries.iter().map(Entry::key).collect::<Vec<_>>()))
}

#[test]
fn finds_every_kind_of_pdf_metadata() {
    let entries = inspect(&fixture().bytes);

    assert_eq!(find(&entries, "PDF", "Author").value, "Ada Lovelace");
    assert_eq!(find(&entries, "PDF", "Author").category, Category::Author);
    assert_eq!(find(&entries, "PDF", "Producer").category, Category::Software);
    assert_eq!(find(&entries, "PDF", "Company").value, "Analytical Engines Ltd");
    assert_eq!(find(&entries, "PDF", "CreationDate").category, Category::Time);
    assert_eq!(find(&entries, "PDF", "Title").category, Category::Description);
    assert_eq!(find(&entries, "PDF", "ID").category, Category::Other);
    assert_eq!(find(&entries, "PDF", "Thumb").category, Category::Thumbnail);
    assert_eq!(find(&entries, "PDF", "PieceInfo.InDesign").category, Category::Software);
    assert_eq!(find(&entries, "PDF", "PieceInfo.InDesign").value, "D:20240101000000Z");
    assert_eq!(find(&entries, "PDF", "JavaScript").category, Category::Embedded);
    assert!(find(&entries, "PDF", "JavaScript").value.contains("hello from the author"));
    assert_eq!(find(&entries, "PDF", "EmbeddedFile notes.txt").category, Category::Embedded);
    assert!(find(&entries, "PDF", "EmbeddedFile notes.txt").value.contains("16 B"));
    assert_eq!(find(&entries, "PDF-annotation", "T").value, "Grace Hopper");
    assert_eq!(find(&entries, "PDF-annotation", "T").category, Category::Author);
    assert_eq!(find(&entries, "PDF-annotation", "M").category, Category::Time);
    assert_eq!(find(&entries, "XMP-dc", "creator").value, "Ada Lovelace");
    assert_eq!(find(&entries, "XMP-Iptc4xmpExt", "DigitalSourceType").category, Category::Ai);
    assert!(!entries.iter().any(|entry| entry.name == "PreviousRevisions"));
}

#[test]
fn cleaning_leaves_no_metadata_and_the_same_pages() {
    let fixture = fixture();
    let before = inspect(&fixture.bytes);
    let (cleaned, sanitized) = clean(&fixture.bytes);
    let after = inspect(&cleaned);

    assert!(after.is_empty(), "still reported: {:?}", after.iter().map(Entry::key).collect::<Vec<_>>());
    assert_eq!(before.len(), 18, "{:?}", before.iter().map(Entry::key).collect::<Vec<_>>());
    assert!(sanitized.notes.iter().any(|note| note.contains("Scripts were removed")));

    let reloaded = Document::load_mem(&cleaned).unwrap();
    assert_eq!(reloaded.get_pages().len(), fixture.pages);
    assert!(!reloaded.trailer.has(b"Info"));
    assert!(!reloaded.trailer.has(b"ID"));
    assert_eq!(count(&cleaned, b"%%EOF"), 1);
}

#[test]
fn earlier_revisions_are_counted_and_collapse_to_one() {
    let fixture = fixture();
    let bytes = append_revision(&fixture);
    let entries = inspect(&bytes);
    assert_eq!(find(&entries, "PDF", "Author").value, "Mallory");
    assert_eq!(find(&entries, "PDF", "PreviousRevisions").value, "2");

    let (cleaned, _) = clean(&bytes);
    assert_eq!(count(&cleaned, b"%%EOF"), 1);
    assert!(inspect(&cleaned).is_empty());
    assert!(!String::from_utf8_lossy(&cleaned).contains("Mallory"));
}

#[test]
fn encrypted_and_malformed_files_are_rejected() {
    let mut fixture = fixture();
    let mut document = Document::load_mem(&fixture.bytes).unwrap();
    let encryption = document.add_object(dict(&[
        ("Filter", name("Standard")),
        ("V", 2.into()),
        ("R", 3.into()),
        ("O", Object::String(vec![0x11; 32], StringFormat::Hexadecimal)),
        ("U", Object::String(vec![0x22; 32], StringFormat::Hexadecimal)),
        ("P", (-1).into()),
    ]));
    document.trailer.set("Encrypt", encryption);
    fixture.bytes.clear();
    document.save_to(&mut fixture.bytes).unwrap();

    let tools = ExternalTools::default();
    let input = Input { bytes: &fixture.bytes, path: Path::new("locked.pdf"), format: FileFormat::Pdf, tools: &tools };
    assert!(matches!(PdfHandler.inspect(&input), Err(Error::Encrypted(FileFormat::Pdf))));
    assert!(matches!(PdfHandler.sanitize(&input, &mut Vec::new(), &SanitizeOptions::default()), Err(Error::Encrypted(_))));

    let truncated = b"%PDF-1.7\n1 0 obj\n<< /Type /Catalog /Pages 2 0 R";
    let tools = ExternalTools::default();
    let input = Input { bytes: truncated, path: Path::new("broken.pdf"), format: FileFormat::Pdf, tools: &tools };
    assert!(matches!(PdfHandler.inspect(&input), Err(Error::Malformed { .. })));
    assert!(matches!(PdfHandler.sanitize(&input, &mut Vec::new(), &SanitizeOptions::default()), Err(Error::Malformed { .. })));
}

fn count(bytes: &[u8], needle: &[u8]) -> usize {
    bytes.windows(needle.len()).filter(|window| *window == needle).count()
}

#[test]
fn form_widgets_keep_their_field_names() {
    let mut document = Document::with_version("1.7");
    let pages_id = document.new_object_id();
    let widget = document.add_object(dict(&[
        ("Type", name("Annot")),
        ("Subtype", name("Widget")),
        ("Rect", rect()),
        ("T", text("customer_name")),
        ("FT", name("Tx")),
    ]));
    let page = document.add_object(dict(&[
        ("Type", name("Page")),
        ("Parent", pages_id.into()),
        ("MediaBox", Object::Array(vec![0.into(), 0.into(), 595.into(), 842.into()])),
        ("Annots", Object::Array(vec![widget.into()])),
    ]));
    document.objects.insert(
        pages_id,
        Object::Dictionary(dict(&[("Type", name("Pages")), ("Kids", Object::Array(vec![page.into()])), ("Count", 1.into())])),
    );
    let catalog = document.add_object(dict(&[("Type", name("Catalog")), ("Pages", pages_id.into())]));
    document.trailer.set("Root", catalog);
    let mut bytes = Vec::new();
    document.save_to(&mut bytes).unwrap();

    assert!(inspect(&bytes).is_empty());
    let (cleaned, _) = clean(&bytes);
    let reloaded = Document::load_mem(&cleaned).unwrap();
    let field = reloaded.get_object(widget).unwrap().as_dict().unwrap();
    assert_eq!(field.get(b"T").unwrap().as_str().unwrap(), b"customer_name");
}

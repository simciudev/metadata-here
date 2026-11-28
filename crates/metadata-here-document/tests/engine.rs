//! Runs the whole engine over one PDF and one Word document.

use std::fs;
use std::io::{Cursor, Write};

use lopdf::{Dictionary, Document, Object, StringFormat};
use metadata_here_core::{Category, CleanOptions, Engine, OutputTarget, Status};
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

const CORE: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:creator>Ada Lovelace</dc:creator><cp:lastModifiedBy>Grace Hopper</cp:lastModifiedBy></cp:coreProperties>"#;

const DOCUMENT: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p w:rsidR="00A1B2C3"><w:r><w:t>Quarterly plan</w:t></w:r></w:p></w:body></w:document>"#;

const COMMENTS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:comments xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:comment w:id="0" w:author="Grace Hopper" w:date="2024-02-03T04:05:06Z" w:initials="GH"><w:p><w:r><w:t>Check this</w:t></w:r></w:p></w:comment></w:comments>"#;

fn docx() -> Vec<u8> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, contents) in [("docProps/core.xml", CORE), ("word/document.xml", DOCUMENT), ("word/comments.xml", COMMENTS)] {
        writer.start_file(name, SimpleFileOptions::default()).unwrap();
        writer.write_all(contents.as_bytes()).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

fn name(value: &str) -> Object {
    Object::Name(value.as_bytes().to_vec())
}

fn text(value: &str) -> Object {
    Object::String(value.as_bytes().to_vec(), StringFormat::Literal)
}

fn pdf() -> Vec<u8> {
    let mut document = Document::with_version("1.7");
    let pages_id = document.new_object_id();
    let mut annotation = Dictionary::new();
    annotation.set("Type", name("Annot"));
    annotation.set("Subtype", name("Text"));
    annotation.set("Rect", Object::Array(vec![10.into(), 10.into(), 20.into(), 20.into()]));
    annotation.set("T", text("Ada Lovelace"));
    annotation.set("M", text("D:20240203040506Z"));
    let comment = document.add_object(annotation);
    let page = document.add_object({
        let mut page = Dictionary::new();
        page.set("Type", name("Page"));
        page.set("Parent", pages_id);
        page.set("MediaBox", Object::Array(vec![0.into(), 0.into(), 595.into(), 842.into()]));
        page.set("Annots", Object::Array(vec![comment.into()]));
        page
    });
    let mut pages = Dictionary::new();
    pages.set("Type", name("Pages"));
    pages.set("Kids", Object::Array(vec![page.into()]));
    pages.set("Count", 1);
    document.objects.insert(pages_id, Object::Dictionary(pages));
    let mut catalog = Dictionary::new();
    catalog.set("Type", name("Catalog"));
    catalog.set("Pages", pages_id);
    let catalog_id = document.add_object(catalog);
    document.trailer.set("Root", catalog_id);
    let mut info = Dictionary::new();
    info.set("Author", text("Ada Lovelace"));
    info.set("Producer", text("Adobe PDF Library"));
    info.set("Title", text("Quarterly plan"));
    let info_id = document.add_object(info);
    document.trailer.set("Info", info_id);
    let mut bytes = Vec::new();
    document.save_to(&mut bytes).unwrap();
    bytes
}

fn engine() -> Engine {
    Engine::builder().handlers(metadata_here_document::handlers()).build()
}

#[test]
fn a_word_document_is_cleaned_and_verified() {
    let directory = tempfile::tempdir().unwrap();
    let original = directory.path().join("plan.docx");
    fs::write(&original, docx()).unwrap();

    let report = engine().clean(&original, &CleanOptions::default()).unwrap();

    assert_eq!(report.status, Status::Passed);
    assert!(report.removed.iter().any(|entry| entry.source == "OOXML-core" && entry.category == Category::Author));
    assert!(report.removed.iter().any(|entry| entry.name == "w:comment@w:author"));
    assert!(report.removed.iter().any(|entry| entry.name == "w:rsid"));

    let cleaned = directory.path().join("plan.clean.docx");
    assert!(cleaned.exists());
    let inspection = engine().inspect(&cleaned).unwrap();
    assert!(inspection.entries.is_empty(), "{:?}", inspection.entries.iter().map(|e| e.key()).collect::<Vec<_>>());
    assert!(!fs::read(&original).unwrap().is_empty());
}

#[test]
fn a_pdf_is_cleaned_and_verified() {
    let directory = tempfile::tempdir().unwrap();
    let original = directory.path().join("plan.pdf");
    fs::write(&original, pdf()).unwrap();

    let options = CleanOptions { output: OutputTarget::InPlace, ..CleanOptions::default() };
    let report = engine().clean(&original, &options).unwrap();

    assert_eq!(report.status, Status::Passed);
    assert!(report.removed.iter().any(|entry| entry.name == "Author"));
    assert!(report.removed.iter().any(|entry| entry.source == "PDF-annotation"));
    let cleaned = fs::read(&original).unwrap();
    assert!(!String::from_utf8_lossy(&cleaned).contains("Ada Lovelace"));
    assert!(engine().inspect(&original).unwrap().entries.is_empty());
}

fn odt() -> Vec<u8> {
    use zip::CompressionMethod;
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    writer.start_file("mimetype", SimpleFileOptions::default().compression_method(CompressionMethod::Stored)).unwrap();
    writer.write_all(b"application/vnd.oasis.opendocument.text").unwrap();
    let meta = r#"<?xml version="1.0" encoding="UTF-8"?><office:document-meta xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:meta="urn:oasis:names:tc:opendocument:xmlns:meta:1.0"><office:meta><meta:initial-creator>Ada Lovelace</meta:initial-creator><dc:date>2024-02-03T04:05:06</dc:date></office:meta></office:document-meta>"#;
    let content = r#"<?xml version="1.0" encoding="UTF-8"?><office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0"><office:body><office:text><text:p>Quarterly plan</text:p></office:text></office:body></office:document-content>"#;
    for (name, contents) in [("content.xml", content), ("meta.xml", meta)] {
        writer.start_file(name, SimpleFileOptions::default().compression_method(CompressionMethod::Deflated)).unwrap();
        writer.write_all(contents.as_bytes()).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

#[test]
fn an_opendocument_text_is_cleaned_and_verified() {
    let directory = tempfile::tempdir().unwrap();
    let original = directory.path().join("plan.odt");
    fs::write(&original, odt()).unwrap();

    let report = engine().clean(&original, &CleanOptions::default()).unwrap();

    assert_eq!(report.status, Status::Passed);
    assert!(report.removed.iter().any(|entry| entry.source == "ODF-meta" && entry.category == Category::Author));
    let cleaned = directory.path().join("plan.clean.odt");
    assert!(cleaned.exists());
    assert!(engine().inspect(&cleaned).unwrap().entries.is_empty());
    assert!(!fs::read(&original).unwrap().is_empty());
}

//! Fixtures and checks for the Office Open XML handler.

use std::io::{Cursor, Write};
use std::path::Path;
use std::sync::OnceLock;

use metadata_here_core::{Category, Entry, Error, ExternalTools, FileFormat, FormatHandler, Input, SanitizeOptions, Sanitized};
use metadata_here_document::OoxmlHandler;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, DateTime, ZipArchive, ZipWriter};

const CONTENT_TYPES: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="jpeg" ContentType="image/jpeg"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/docProps/core.xml" ContentType="application/vnd.openxmlformats-package.core-properties+xml"/><Override PartName="/docProps/app.xml" ContentType="application/vnd.openxmlformats-officedocument.extended-properties+xml"/><Override PartName="/docProps/custom.xml" ContentType="application/vnd.openxmlformats-officedocument.custom-properties+xml"/></Types>"#;

const PACKAGE_RELS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/><Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/extended-properties" Target="docProps/app.xml"/><Relationship Id="rId4" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/custom-properties" Target="docProps/custom.xml"/></Relationships>"#;

const WORD_DOCUMENT: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" xmlns:w14="http://schemas.microsoft.com/office/word/2010/wordml" mc:Ignorable="w14"><w:body><w:p w:rsidR="00A1B2C3" w:rsidRDefault="00A1B2C3" w14:paraId="1A2B3C4D"><w:r><w:t>Quarterly plan</w:t></w:r><w:ins w:id="1" w:author="Ada Lovelace" w:date="2024-01-02T03:04:05Z"><w:r><w:t xml:space="preserve"> and an edit</w:t></w:r></w:ins></w:p><w:sectPr/></w:body></w:document>"#;

const WORD_SETTINGS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:settings xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><w:attachedTemplate r:id="rId9"/><w:rsids><w:rsidRoot w:val="00A1B2C3"/><w:rsid w:val="00A1B2C4"/></w:rsids></w:settings>"#;

const WORD_SETTINGS_RELS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId9" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/attachedTemplate" Target="file:///C:\Users\Ada\Templates\Letter.dotm" TargetMode="External"/></Relationships>"#;

const WORD_COMMENTS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:comments xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:comment w:id="0" w:author="Grace Hopper" w:date="2024-02-03T04:05:06Z" w:initials="GH"><w:p><w:r><w:t>Check this</w:t></w:r></w:p></w:comment></w:comments>"#;

const WORD_PEOPLE: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:people xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:person w:author="Ada Lovelace"/></w:people>"#;

const CORE: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:dcterms="http://purl.org/dc/terms/" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><dc:title>Quarterly plan</dc:title><dc:description>Internal budget</dc:description><dc:creator>Ada Lovelace</dc:creator><cp:lastModifiedBy>Grace Hopper</cp:lastModifiedBy><cp:revision>7</cp:revision><dcterms:created xsi:type="dcterms:W3CDTF">2024-01-02T03:04:05Z</dcterms:created><dcterms:modified xsi:type="dcterms:W3CDTF">2024-02-03T04:05:06Z</dcterms:modified><cp:lastPrinted>2024-01-05T00:00:00Z</cp:lastPrinted></cp:coreProperties>"#;

const APP: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/extended-properties" xmlns:vt="http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes"><Application>Microsoft Office Word</Application><AppVersion>16.0000</AppVersion><Company>Analytical Engines Ltd</Company><Manager>Charles Babbage</Manager><TotalTime>42</TotalTime><Template>Letter.dotm</Template><HyperlinkBase>C:\Users\Ada\Documents</HyperlinkBase></Properties>"#;

const CUSTOM: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/custom-properties" xmlns:vt="http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes"><property fmtid="{D5CDD505-2E9C-101B-9397-08002B2CF9AE}" pid="2" name="Author"><vt:lpwstr>Ada Lovelace</vt:lpwstr></property><property fmtid="{D5CDD505-2E9C-101B-9397-08002B2CF9AE}" pid="3" name="Client"><vt:lpwstr>Analytical Engines</vt:lpwstr></property></Properties>"#;

const XLSX_WORKBOOK: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" xmlns:x15ac="http://schemas.microsoft.com/office/spreadsheetml/2010/11/ac" mc:Ignorable="x15ac"><x15ac:absPath url="/Users/ada/Budget/"/><sheets><sheet name="Sheet1" sheetId="1" r:id="rId1" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"/></sheets></workbook>"#;

const XLSX_COMMENTS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<comments xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><authors><author>Ada Lovelace</author></authors><commentList><comment ref="B2" authorId="0"><text><r><t>Check the total</t></r></text></comment></commentList></comments>"#;

const XLSX_PERSONS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<personList xmlns="http://schemas.microsoft.com/office/spreadsheetml/2018/threadedcomments"><person displayName="Ada Lovelace" id="{11111111-2222-3333-4444-555555555555}" userId="ada@example.com" providerId="None"/></personList>"#;

const XLSX_THREADED: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<ThreadedComments xmlns="http://schemas.microsoft.com/office/spreadsheetml/2018/threadedcomments"><threadedComment ref="B2" dT="2024-02-03T04:05:06Z" personId="{11111111-2222-3333-4444-555555555555}" id="{99999999-2222-3333-4444-555555555555}"><text>Check the total</text></threadedComment></ThreadedComments>"#;

const PPT_COMMENT_AUTHORS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:cmAuthorLst xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cmAuthor id="0" name="Ada Lovelace" initials="AL" lastIdx="1" clrIdx="0"/></p:cmAuthorLst>"#;

const PPT_AUTHORS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p14:authorLst xmlns:p14="http://schemas.microsoft.com/office/powerpoint/2010/main"><p14:author id="{11111111-2222-3333-4444-555555555555}" name="Ada Lovelace" userId="ada@example.com" providerId="None"/></p14:authorLst>"#;

const PPT_COMMENT: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:cmLst xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cm authorId="0" dt="2024-02-03T04:05:06Z" idx="1"><p:pos x="10" y="20"/><p:text>Nice chart</p:text></p:cm></p:cmLst>"#;

const PRESENTATION: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:sldIdLst><p:sldId id="256" r:id="rId2" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"/></p:sldIdLst></p:presentation>"#;

fn zip(parts: &[(&str, &str)]) -> Vec<u8> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, contents) in parts {
        writer.start_file(*name, SimpleFileOptions::default().compression_method(CompressionMethod::Deflated)).unwrap();
        writer.write_all(contents.as_bytes()).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

fn docx() -> Vec<u8> {
    zip(&[
        ("[Content_Types].xml", CONTENT_TYPES),
        ("_rels/.rels", PACKAGE_RELS),
        ("word/document.xml", WORD_DOCUMENT),
        ("word/settings.xml", WORD_SETTINGS),
        ("word/_rels/settings.xml.rels", WORD_SETTINGS_RELS),
        ("word/comments.xml", WORD_COMMENTS),
        ("word/people.xml", WORD_PEOPLE),
        ("docProps/core.xml", CORE),
        ("docProps/app.xml", APP),
        ("docProps/custom.xml", CUSTOM),
        ("docProps/thumbnail.jpeg", "\u{0}\u{1}thumbnail bytes"),
    ])
}

fn xlsx() -> Vec<u8> {
    zip(&[
        ("[Content_Types].xml", CONTENT_TYPES),
        ("_rels/.rels", PACKAGE_RELS),
        ("xl/workbook.xml", XLSX_WORKBOOK),
        ("xl/comments1.xml", XLSX_COMMENTS),
        ("xl/persons/person.xml", XLSX_PERSONS),
        ("xl/threadedComments/threadedComment1.xml", XLSX_THREADED),
        ("docProps/core.xml", CORE),
    ])
}

fn pptx() -> Vec<u8> {
    zip(&[
        ("[Content_Types].xml", CONTENT_TYPES),
        ("_rels/.rels", PACKAGE_RELS),
        ("ppt/presentation.xml", PRESENTATION),
        ("ppt/commentAuthors.xml", PPT_COMMENT_AUTHORS),
        ("ppt/authors.xml", PPT_AUTHORS),
        ("ppt/comments/comment1.xml", PPT_COMMENT),
        ("docProps/core.xml", CORE),
    ])
}

fn tools() -> &'static ExternalTools {
    static TOOLS: OnceLock<ExternalTools> = OnceLock::new();
    TOOLS.get_or_init(ExternalTools::default)
}

fn input(bytes: &[u8], format: FileFormat) -> Input<'_> {
    Input { bytes, path: Path::new("report"), format, tools: tools() }
}

fn inspect(bytes: &[u8], format: FileFormat) -> Vec<Entry> {
    OoxmlHandler.inspect(&input(bytes, format)).unwrap_or_else(|error| panic!("inspect failed: {error}"))
}

fn clean(bytes: &[u8], format: FileFormat) -> (Vec<u8>, Sanitized) {
    let mut out = Vec::new();
    let sanitized = OoxmlHandler.sanitize(&input(bytes, format), &mut out, &SanitizeOptions::default()).unwrap();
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
    std::io::Read::read_to_string(&mut entry, &mut contents).unwrap();
    Some(contents)
}

fn part_bytes(bytes: &[u8], name: &str) -> Option<Vec<u8>> {
    let mut archive = ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut entry = archive.by_name(name).ok()?;
    let mut contents = Vec::new();
    std::io::Read::read_to_end(&mut entry, &mut contents).unwrap();
    Some(contents)
}

fn parts(bytes: &[u8]) -> Vec<String> {
    let mut archive = ZipArchive::new(Cursor::new(bytes)).unwrap();
    (0..archive.len()).map(|index| archive.by_index(index).unwrap().name().to_string()).collect()
}

#[test]
fn finds_every_kind_of_office_metadata() {
    let entries = inspect(&docx(), FileFormat::Docx);

    assert_eq!(find(&entries, "OOXML-core", "dc:creator").value, "Ada Lovelace");
    assert_eq!(find(&entries, "OOXML-core", "dc:creator").category, Category::Author);
    assert_eq!(find(&entries, "OOXML-core", "cp:lastModifiedBy").category, Category::Author);
    assert_eq!(find(&entries, "OOXML-core", "dcterms:created").category, Category::Time);
    assert_eq!(find(&entries, "OOXML-core", "cp:revision").category, Category::Time);
    assert_eq!(find(&entries, "OOXML-core", "cp:lastPrinted").category, Category::Time);
    assert_eq!(find(&entries, "OOXML-core", "dc:title").category, Category::Description);
    assert_eq!(find(&entries, "OOXML-core", "dc:description").category, Category::Description);
    assert_eq!(find(&entries, "OOXML-core", "dc:description").value, "Internal budget");
    assert_eq!(find(&entries, "OOXML-app", "Application").value, "Microsoft Office Word");
    assert_eq!(find(&entries, "OOXML-app", "Application").category, Category::Software);
    assert_eq!(find(&entries, "OOXML-app", "Company").category, Category::Author);
    assert_eq!(find(&entries, "OOXML-app", "Manager").value, "Charles Babbage");
    assert_eq!(find(&entries, "OOXML-custom", "Client").value, "Analytical Engines");
    assert_eq!(find(&entries, "OOXML-custom", "Author").category, Category::Author);
    assert_eq!(find(&entries, "OOXML-thumbnail", "docProps/thumbnail.jpeg").category, Category::Thumbnail);
    assert_eq!(find(&entries, "OOXML-comments", "w:comment@w:author").value, "Grace Hopper");
    assert_eq!(find(&entries, "OOXML-comments", "w:person@w:author").value, "Ada Lovelace");
    assert_eq!(find(&entries, "OOXML-revisions", "w:ins@w:author").value, "Ada Lovelace");
    assert_eq!(find(&entries, "OOXML-revisions", "w:ins@w:date").category, Category::Time);
    assert_eq!(find(&entries, "OOXML-paths", "w:attachedTemplate").category, Category::Author);
    let leaked = find(&entries, "OOXML-paths", "Relationship@Target");
    assert!(leaked.value.contains("Letter.dotm"), "{}", leaked.value);
    assert_eq!(find(&entries, "OOXML-revisions", "w:rsid").category, Category::Other);
    assert!(find(&entries, "OOXML-revisions", "w:rsid").value.ends_with("session ids"));
}

#[test]
fn cleaning_leaves_a_valid_document_without_metadata() {
    let original = docx();
    let (cleaned, sanitized) = clean(&original, FileFormat::Docx);
    let after = inspect(&cleaned, FileFormat::Docx);

    assert!(after.is_empty(), "still reported: {:?}", after.iter().map(Entry::key).collect::<Vec<_>>());
    assert_eq!(sanitized.notes, vec!["Links to files on this computer were cleared, so they no longer open anything".to_string()]);

    let names = parts(&cleaned);
    assert!(!names.iter().any(|name| name == "docProps/custom.xml"));
    assert!(!names.iter().any(|name| name.starts_with("docProps/thumbnail")));
    assert!(names.iter().any(|name| name == "word/document.xml"));

    let document = part(&cleaned, "word/document.xml").unwrap();
    assert!(document.contains("Quarterly plan"));
    assert!(document.contains(" and an edit"));
    assert!(document.contains("w:author=\"Author\""));
    assert!(document.contains("mc:Ignorable=\"w14\""));
    assert!(!document.contains("rsid"));
    assert!(!document.contains("Ada Lovelace"));

    let comments = part(&cleaned, "word/comments.xml").unwrap();
    assert!(comments.contains("w:author=\"Author\""));
    assert!(comments.contains("w:initials=\"A\""));
    assert!(comments.contains("Check this"));
    assert!(!comments.contains("Grace Hopper"));
    assert!(!comments.contains("2024-02-03"));

    let settings = part(&cleaned, "word/settings.xml").unwrap();
    assert!(!settings.contains("attachedTemplate"));
    assert!(!settings.contains("rsids"));

    let rels = part(&cleaned, "word/_rels/settings.xml.rels").unwrap();
    assert!(!rels.contains("Letter.dotm"));
    assert!(rels.contains("Target=\"file:///\""), "{rels}");

    let content_types = part(&cleaned, "[Content_Types].xml").unwrap();
    assert!(!content_types.contains("custom.xml"));
    assert!(content_types.contains("word/document.xml"));
    let package_rels = part(&cleaned, "_rels/.rels").unwrap();
    assert!(!package_rels.contains("custom.xml"));
    assert!(package_rels.contains("word/document.xml"));

    let core = part(&cleaned, "docProps/core.xml").unwrap();
    assert!(!core.contains("Ada Lovelace"));
    assert!(core.contains("cp:coreProperties"));
    let app = part(&cleaned, "docProps/app.xml").unwrap();
    assert!(!app.contains("Analytical Engines"));
    assert!(app.contains("Properties"));
}

#[test]
fn spreadsheets_lose_their_comment_authors_and_paths() {
    let original = xlsx();
    let entries = inspect(&original, FileFormat::Xlsx);
    assert_eq!(find(&entries, "OOXML-comments", "author").value, "Ada Lovelace");
    assert_eq!(find(&entries, "OOXML-comments", "person@displayName").value, "Ada Lovelace");
    assert_eq!(find(&entries, "OOXML-comments", "threadedComment@dT").category, Category::Time);
    assert_eq!(find(&entries, "OOXML-paths", "x15ac:absPath").category, Category::Author);

    let (cleaned, _) = clean(&original, FileFormat::Xlsx);
    assert!(inspect(&cleaned, FileFormat::Xlsx).is_empty());

    let comments = part(&cleaned, "xl/comments1.xml").unwrap();
    assert!(comments.contains("<author>Author</author>"));
    assert!(comments.contains("Check the total"));
    let persons = part(&cleaned, "xl/persons/person.xml").unwrap();
    assert!(persons.contains("displayName=\"Author\""));
    assert!(!persons.contains("ada@example.com"));
    let threaded = part(&cleaned, "xl/threadedComments/threadedComment1.xml").unwrap();
    assert!(!threaded.contains("2024-02-03"));
    assert!(threaded.contains("Check the total"));
    let workbook = part(&cleaned, "xl/workbook.xml").unwrap();
    assert!(!workbook.contains("absPath"));
    assert!(workbook.contains("Sheet1"));
}

#[test]
fn presentations_lose_their_comment_authors() {
    let original = pptx();
    let entries = inspect(&original, FileFormat::Pptx);
    assert_eq!(find(&entries, "OOXML-comments", "p:cmAuthor@name").value, "Ada Lovelace");
    assert_eq!(find(&entries, "OOXML-comments", "p:cmAuthor@initials").value, "AL");
    assert_eq!(find(&entries, "OOXML-comments", "p14:author@name").value, "Ada Lovelace");
    assert_eq!(find(&entries, "OOXML-comments", "p:cm@dt").category, Category::Time);

    let (cleaned, _) = clean(&original, FileFormat::Pptx);
    assert!(inspect(&cleaned, FileFormat::Pptx).is_empty());

    let authors = part(&cleaned, "ppt/commentAuthors.xml").unwrap();
    assert!(authors.contains("name=\"Author\""));
    assert!(authors.contains("initials=\"A\""));
    assert!(!authors.contains("Ada Lovelace"));
    let comment = part(&cleaned, "ppt/comments/comment1.xml").unwrap();
    assert!(comment.contains("Nice chart"));
    assert!(!comment.contains("2024-02-03"));
    assert!(part(&cleaned, "ppt/presentation.xml").unwrap().contains("sldIdLst"));
}

#[test]
fn part_timestamps_are_reported_and_normalised() {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    let stamp = DateTime::from_date_and_time(2024, 5, 6, 7, 8, 10).unwrap();
    for (name, contents) in [("word/document.xml", WORD_DOCUMENT), ("docProps/core.xml", CORE)] {
        writer.start_file(name, SimpleFileOptions::default().last_modified_time(stamp)).unwrap();
        writer.write_all(contents.as_bytes()).unwrap();
    }
    let original = writer.finish().unwrap().into_inner();

    let entries = inspect(&original, FileFormat::Docx);
    assert_eq!(find(&entries, "OOXML-package", "PartTimestamps").category, Category::Time);

    let (cleaned, _) = clean(&original, FileFormat::Docx);
    assert!(inspect(&cleaned, FileFormat::Docx).iter().all(|entry| entry.name != "PartTimestamps"));
    let mut archive = ZipArchive::new(Cursor::new(&cleaned)).unwrap();
    for index in 0..archive.len() {
        assert_eq!(archive.by_index(index).unwrap().last_modified(), Some(DateTime::default()));
    }
}

#[test]
fn embedded_pictures_are_reported_and_kept_with_a_note() {
    let mut jpeg = vec![0xFF, 0xD8];
    let payload = b"Exif\0\0MM\0* camera model";
    let length = u16::try_from(payload.len() + 2).unwrap();
    jpeg.extend_from_slice(&[0xFF, 0xE1]);
    jpeg.extend_from_slice(&length.to_be_bytes());
    jpeg.extend_from_slice(payload);
    jpeg.extend_from_slice(&[0xFF, 0xD9]);

    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    writer.start_file("word/document.xml", SimpleFileOptions::default()).unwrap();
    writer.write_all(WORD_DOCUMENT.as_bytes()).unwrap();
    writer.start_file("word/media/image1.jpeg", SimpleFileOptions::default()).unwrap();
    writer.write_all(&jpeg).unwrap();
    let original = writer.finish().unwrap().into_inner();

    let entries = inspect(&original, FileFormat::Docx);
    assert_eq!(find(&entries, "OOXML-media", "word/media/image1.jpeg").category, Category::Device);
    let (cleaned, sanitized) = clean(&original, FileFormat::Docx);
    assert!(sanitized.notes.iter().any(|note| note.contains("Images inside the document")));
    assert!(part_bytes(&cleaned, "word/media/image1.jpeg").is_some());
}

#[test]
fn malformed_packages_are_rejected() {
    let garbage = b"PK\x03\x04 this is not a zip archive at all";
    let broken = input(garbage, FileFormat::Docx);
    assert!(matches!(OoxmlHandler.inspect(&broken), Err(Error::Malformed { .. })));
    assert!(matches!(OoxmlHandler.sanitize(&broken, &mut Vec::new(), &SanitizeOptions::default()), Err(Error::Malformed { .. })));

    let broken_xml = zip(&[("word/document.xml", "<w:document><w:body>")]);
    assert!(matches!(OoxmlHandler.inspect(&input(&broken_xml, FileFormat::Docx)), Err(Error::Malformed { .. })));
    assert!(matches!(
        OoxmlHandler.sanitize(&input(&broken_xml, FileFormat::Docx), &mut Vec::new(), &SanitizeOptions::default()),
        Err(Error::Malformed { .. })
    ));
}

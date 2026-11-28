//! Runs one real file through the whole engine, driven by the app's own
//! background pipeline and file list, exactly as the window drives it.

use std::fs;
use std::path::{Path, PathBuf};

use flume::Receiver;
use metadata_here::{CleanOptions, Engine, OutputTarget, ReportSigner, SanitizeOptions, Status};

use crate::pipeline::{self, Event};
use crate::state::{FileList, RowState, Tone};

fn engine() -> Engine {
    Engine::builder().handlers(metadata_here::handlers()).signer(ReportSigner::from_seed([9; 32])).build()
}

const XMP: &str = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description rdf:about="" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:Iptc4xmpExt="http://iptc.org/std/Iptc4xmpExt/2008-02-29/"><dc:creator><rdf:Seq><rdf:li>Ada Lovelace</rdf:li></rdf:Seq></dc:creator><Iptc4xmpExt:DigitalSourceType>http://cv.iptc.org/newscodes/digitalsourcetype/trainedAlgorithmicMedia</Iptc4xmpExt:DigitalSourceType></rdf:Description></rdf:RDF></x:xmpmeta>"#;

/// A real JPEG with an XMP packet in its first APP1 segment.
fn jpeg_with_xmp() -> Vec<u8> {
    let pixels = image::RgbImage::from_fn(8, 8, |x, y| image::Rgb([(x * 31) as u8, (y * 31) as u8, 128]));
    let mut encoded = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(pixels).write_to(&mut encoded, image::ImageFormat::Jpeg).expect("the fixture encodes");
    let base = encoded.into_inner();

    let packet = format!("http://ns.adobe.com/xap/1.0/\0{XMP}");
    let length = (packet.len() + 2) as u16;
    let mut out = base[..2].to_vec();
    out.extend_from_slice(&[0xFF, 0xE1]);
    out.extend_from_slice(&length.to_be_bytes());
    out.extend_from_slice(packet.as_bytes());
    out.extend_from_slice(&base[2..]);
    out
}

fn drain(events: &Receiver<Event>) -> Vec<Event> {
    events.try_iter().collect()
}

fn inspected<'a>(events: &'a [Event], path: &Path) -> &'a Result<metadata_here::FileInspection, String> {
    events
        .iter()
        .find_map(|event| match event {
            Event::Inspected { path: event_path, result } if event_path == path => Some(result),
            _ => None,
        })
        .expect("the file was inspected")
}

fn cleaned<'a>(events: &'a [Event], path: &Path) -> &'a Result<Box<pipeline::CleanOutcome>, String> {
    events
        .iter()
        .find_map(|event| match event {
            Event::Cleaned { path: event_path, result } if event_path == path => Some(result),
            _ => None,
        })
        .expect("the file was cleaned")
}

#[test]
fn a_real_photo_is_inspected_cleaned_and_verified() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let original = dir.path().join("photo.jpg");
    fs::write(&original, jpeg_with_xmp()).expect("the fixture is written");

    let engine = engine();
    let (events, incoming) = flume::unbounded();
    let mut files = FileList::default();
    let added = files.add(vec![original.clone()]);

    pipeline::inspect(&engine, &added, &events);
    let inspection = inspected(&drain(&incoming), &original).clone();
    let found = inspection.as_ref().expect("the photo is readable");
    assert!(found.entries.iter().any(|entry| entry.value.contains("Ada Lovelace")), "{:?}", found.entries);
    files.apply_inspection(&original, inspection);

    let row = files.row(&original).expect("the row exists");
    assert_eq!(row.state, RowState::Ready);
    assert!(row.field_count().is_some_and(|fields| fields > 0));
    assert!(row.findings().contains(&metadata_here::Category::Ai));

    let options =
        CleanOptions { output: OutputTarget::Beside { suffix: "clean".into() }, sanitize: SanitizeOptions::default(), sign: true };
    let started = files.begin_clean(&files.all_paths());
    pipeline::clean(&engine, &started, &options, false, &events);
    let outcome = cleaned(&drain(&incoming), &original).clone().expect("the photo cleans");

    assert_eq!(outcome.report.status, Status::Passed);
    assert!(outcome.report.removed.iter().any(|entry| entry.category == metadata_here::Category::Ai));
    assert!(outcome.verified, "the report signature verifies");
    assert_eq!(outcome.output, cleaned_path(&original));
    assert!(outcome.output.exists(), "the cleaned copy is on disk");
    assert!(engine.inspect(&outcome.output).expect("the copy parses").entries.is_empty(), "nothing is left");
    files.apply_clean(&original, Ok(*outcome));

    let row = files.row(&original).expect("the row still exists");
    assert_eq!(row.status(), ("Passed".to_string(), Tone::Positive));
}

#[test]
fn replacing_the_original_keeps_a_backup_when_asked() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let original = dir.path().join("photo.jpg");
    let before = jpeg_with_xmp();
    fs::write(&original, &before).expect("the fixture is written");

    let engine = engine();
    let (events, incoming) = flume::unbounded();
    let options = CleanOptions { output: OutputTarget::InPlace, sanitize: SanitizeOptions::default(), sign: true };
    pipeline::clean(&engine, std::slice::from_ref(&original), &options, true, &events);
    let outcome = cleaned(&drain(&incoming), &original).clone().expect("the photo cleans");

    let backup = outcome.backup.clone().expect("a backup was written");
    assert_eq!(backup, dir.path().join("photo.original.jpg"));
    assert_eq!(fs::read(&backup).expect("the backup is readable"), before, "the backup is the untouched original");
    assert!(engine.inspect(&original).expect("the file still parses").entries.is_empty(), "the original was replaced by the clean copy");
}

#[test]
fn no_backup_is_written_unless_asked() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let original = dir.path().join("photo.jpg");
    fs::write(&original, jpeg_with_xmp()).expect("the fixture is written");

    let (events, incoming) = flume::unbounded();
    let options = CleanOptions { output: OutputTarget::InPlace, sanitize: SanitizeOptions::default(), sign: true };
    pipeline::clean(&engine(), std::slice::from_ref(&original), &options, false, &events);
    let outcome = cleaned(&drain(&incoming), &original).clone().expect("the photo cleans");
    assert!(outcome.backup.is_none());
    assert_eq!(fs::read_dir(dir.path()).expect("the folder lists").count(), 1);
}

#[test]
fn a_file_that_is_not_a_supported_format_fails_with_a_reason() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let path = dir.path().join("notes.jpg");
    fs::write(&path, b"not an image at all").expect("the file is written");

    let (events, incoming) = flume::unbounded();
    let mut files = FileList::default();
    let added = files.add(vec![path.clone()]);
    pipeline::inspect(&engine(), &added, &events);
    let error = inspected(&drain(&incoming), &path).clone().expect_err("garbage does not parse");
    assert!(!error.is_empty());
    files.apply_inspection(&path, Err(error.clone()));

    assert_eq!(files.row(&path).expect("the row exists").state, RowState::Failed(error));
    assert_eq!(files.row(&path).expect("the row exists").status().0, "Failed");
}

fn cleaned_path(original: &Path) -> PathBuf {
    original.with_file_name("photo.clean.jpg")
}

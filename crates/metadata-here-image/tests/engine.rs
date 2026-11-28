//! Runs the whole engine over one file per image format.

use std::fs;
use std::path::Path;

use metadata_here_core::{CleanOptions, Engine, FileFormat, OutputTarget, SanitizeOptions, Status};

#[path = "../src/fixtures.rs"]
#[allow(dead_code)]
mod fixtures;

fn engine() -> Engine {
    Engine::builder().handlers(metadata_here_image::handlers()).build()
}

fn clean_report(name: &str, format: FileFormat, bytes: &[u8]) -> (tempfile::TempDir, metadata_here_core::CleanReport, Vec<u8>) {
    let engine = engine();
    assert!(engine.supported_formats().contains(&format));
    let dir = tempfile::tempdir().expect("a temporary folder");
    let original = dir.path().join(name);
    fs::write(&original, bytes).expect("the fixture is written");
    let report = engine.clean(&original, &CleanOptions::default()).expect("the file cleans");
    let cleaned = fs::read(dir.path().join(name.replace('.', ".clean."))).expect("the cleaned copy is readable");
    (dir, report, cleaned)
}

#[test]
fn jpeg_is_cleaned_and_verified() {
    let original = fixtures::jpeg_with_metadata();
    let (_dir, report, cleaned) = clean_report("photo.jpg", FileFormat::Jpeg, &original);
    assert_eq!(report.status, Status::Passed);
    assert!(report.removed.iter().any(|entry| entry.key() == "GPS:GPSLatitude"));
    assert_eq!(report.kept.len(), 1);
    fixtures::assert_same_pixels(&original, &cleaned);
}

#[test]
fn png_is_cleaned_and_verified() {
    let original = fixtures::png_with_metadata(true);
    let (_dir, report, cleaned) = clean_report("photo.png", FileFormat::Png, &original);
    assert_eq!(report.status, Status::Passed);
    assert!(report.removed.iter().any(|entry| entry.key() == "C2PA:ManifestStore"));
    fixtures::assert_same_pixels(&original, &cleaned);
}

#[test]
fn webp_is_cleaned_and_verified() {
    let original = fixtures::webp_with_metadata(6);
    let (_dir, report, cleaned) = clean_report("photo.webp", FileFormat::Webp, &original);
    assert_eq!(report.status, Status::Passed);
    assert!(report.removed.iter().any(|entry| entry.key() == "EXIF:Make"));
    fixtures::assert_same_pixels(&original, &cleaned);
}

#[test]
fn gif_is_cleaned_and_verified() {
    let original = fixtures::gif_with_metadata();
    let (_dir, report, cleaned) = clean_report("photo.gif", FileFormat::Gif, &original);
    assert_eq!(report.status, Status::Passed);
    assert!(report.removed.iter().any(|entry| entry.key() == "GIF:Comment"));
    fixtures::assert_same_pixels(&original, &cleaned);
}

#[test]
fn tiff_is_cleaned_and_verified() {
    let original = fixtures::tiff_bytes(true, 6, true);
    let (_dir, report, cleaned) = clean_report("photo.tif", FileFormat::Tiff, &original);
    assert_eq!(report.status, Status::Passed);
    assert!(report.removed.iter().any(|entry| entry.key() == "IPTC:By-line"));
    fixtures::assert_same_pixels(&original, &cleaned);
}

#[test]
fn dropped_orientation_and_profile_leave_nothing_behind() {
    let options = CleanOptions {
        output: OutputTarget::InPlace,
        sanitize: SanitizeOptions { keep_color_profile: false, keep_orientation: false },
        sign: false,
    };
    let dir = tempfile::tempdir().expect("a temporary folder");
    let original = dir.path().join("photo.jpg");
    fs::write(&original, fixtures::jpeg_with_metadata()).expect("the fixture is written");
    let report = engine().clean(&original, &options).expect("the file cleans");
    assert_eq!(report.status, Status::Passed);
    assert!(report.kept.is_empty() && report.remaining.is_empty());
}

#[test]
fn files_with_no_metadata_still_verify() {
    for (name, format, bytes) in [
        ("clean.jpg", FileFormat::Jpeg, fixtures::base_jpeg()),
        ("clean.png", FileFormat::Png, fixtures::base_png()),
        ("clean.gif", FileFormat::Gif, fixtures::base_gif()),
        ("clean.webp", FileFormat::Webp, fixtures::base_webp()),
    ] {
        let (_dir, report, cleaned) = clean_report(name, format, &bytes);
        assert_eq!(report.status, Status::Passed, "{name}");
        assert!(report.removed.is_empty(), "{name}");
        fixtures::assert_same_pixels(&bytes, &cleaned);
    }
}

#[test]
fn unsupported_formats_are_left_to_other_crates() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let path = dir.path().join("notes.txt");
    fs::write(&path, b"hello").expect("written");
    assert!(engine().inspect(Path::new(&path)).is_err());
}

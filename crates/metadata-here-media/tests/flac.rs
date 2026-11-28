mod fixtures;

use metadata_here_core::{Category, FileFormat};
use metadata_here_media::handlers;

const FLAC: FileFormat = FileFormat::Flac;

#[test]
fn a_flac_handler_is_registered() {
    assert!(handlers().iter().any(|handler| handler.formats().contains(&FLAC)));
}

#[test]
fn inspect_reads_vorbis_comments_and_pictures() {
    let entries = fixtures::inspect(&fixtures::flac(), FLAC);
    let names = fixtures::names(&entries);
    assert!(names.iter().any(|name| name == "Title"), "{names:?}");
    assert!(names.iter().any(|name| name == "Artist"));
    assert!(names.iter().any(|name| name == "Vendor"), "{names:?}");
    let picture = entries.iter().find(|entry| entry.name.starts_with("Picture")).expect("a picture entry");
    assert_eq!(picture.category, Category::Embedded);
    let vendor = entries.iter().find(|entry| entry.name == "Vendor").expect("a vendor entry");
    assert_eq!(vendor.category, Category::Software);
}

#[test]
fn sanitize_keeps_streaminfo_and_seektable_only() {
    let file = fixtures::flac();
    let cleaned = fixtures::sanitize(&file, FLAC);

    let audio_start = file.len() - fixtures::flac_audio().len();
    assert!(cleaned.ends_with(&fixtures::flac_audio()));
    assert!(fixtures::inspect(&cleaned, FLAC).is_empty());
    assert_eq!(FileFormat::sniff(&cleaned), Some(FLAC));

    let blocks = fixtures::flac_blocks(&cleaned);
    assert_eq!(blocks.iter().map(|(kind, _)| *kind).collect::<Vec<_>>(), vec![0, 3], "only STREAMINFO and SEEKTABLE remain");
    assert_eq!(blocks[0].1, fixtures::flac_streaminfo());
    assert!(audio_start > 0);

    let last_header = fixtures::flac_last_block_flag(&cleaned);
    assert!(last_header, "the last kept block must carry the last-block flag");
}

#[test]
fn a_prepended_id3v2_tag_is_stripped() {
    let mut file = fixtures::id3v2(&fixtures::id3_metadata_frames(), 32);
    file.extend(fixtures::flac());
    assert!(fixtures::inspect(&file, FLAC).iter().any(|entry| entry.name == "Title" && entry.value == "Secret Title"));
    let cleaned = fixtures::sanitize(&file, FLAC);
    assert!(fixtures::inspect(&cleaned, FLAC).is_empty());
    let blocks = fixtures::flac_blocks(&cleaned);
    assert_eq!(blocks.iter().map(|(kind, _)| *kind).collect::<Vec<_>>(), vec![0, 3]);
}

#[test]
fn malformed_streams_are_rejected() {
    assert!(fixtures::try_sanitize(b"fLaC", FLAC).is_err());
    assert!(fixtures::try_sanitize(b"fLaC\x00\x00\x00\x22", FLAC).is_err());
    let mut bad = b"fLaC".to_vec();
    bad.extend_from_slice(&[0x00, 0x00, 0x00, 0x22]);
    bad.extend_from_slice(&[0; 10]);
    assert!(fixtures::try_sanitize(&bad, FLAC).is_err());
}

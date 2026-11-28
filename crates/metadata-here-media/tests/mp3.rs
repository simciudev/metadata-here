mod fixtures;

use metadata_here_core::{Category, FileFormat};
use metadata_here_media::handlers;

const MP3: FileFormat = FileFormat::Mp3;

#[test]
fn inspect_reads_every_tag_kind() {
    let entries = fixtures::inspect(&fixtures::mp3(), MP3);
    let names = fixtures::names(&entries);
    for expected in ["Title", "Artist", "Album", "Cover art (front cover)", "Comment (eng): note", "User defined text: location"] {
        assert!(names.iter().any(|name| name == expected), "{expected} missing from {names:?}");
    }
    assert!(entries.iter().any(|entry| entry.value == "Ada Lovelace"));
    assert!(entries.iter().any(|entry| entry.name == "Artist" && entry.value == "APE Artist"));
    assert!(entries.iter().any(|entry| entry.name == "Title" && entry.value == "Old Title" && entry.source == "ID3v1"));
    let location = entries.iter().find(|entry| entry.name.starts_with("User defined text")).expect("the location frame");
    assert_eq!(location.category, Category::Location);
    let cover = entries.iter().find(|entry| entry.name.starts_with("Cover art")).expect("the picture");
    assert_eq!(cover.category, Category::Embedded);
}

#[test]
fn sanitize_leaves_only_the_audio_frames() {
    let file = fixtures::mp3();
    let cleaned = fixtures::sanitize(&file, MP3);
    assert_eq!(cleaned, fixtures::mp3_audio());
    assert!(fixtures::inspect(&cleaned, MP3).is_empty());
    assert_eq!(FileFormat::sniff(&cleaned), Some(MP3));
}

#[test]
fn stacked_leading_tags_are_all_removed() {
    let mut file = fixtures::id3v2(&[fixtures::id3_metadata_frames()[0].clone()], 0);
    file.extend(fixtures::mp3());
    let cleaned = fixtures::sanitize(&file, MP3);
    assert_eq!(cleaned, fixtures::mp3_audio());
}

#[test]
fn appended_tag_with_a_footer_is_removed() {
    let frames = fixtures::id3_metadata_frames();
    let body: Vec<u8> = frames.concat();
    let mut appended = b"ID3".to_vec();
    appended.extend_from_slice(&[4, 0, 0x10]);
    appended.extend_from_slice(&fixtures::syncsafe(body.len()));
    appended.extend_from_slice(&body);
    appended.extend_from_slice(b"3DI");
    appended.extend_from_slice(&[4, 0, 0x10]);
    appended.extend_from_slice(&fixtures::syncsafe(body.len()));

    let mut file = fixtures::mp3_audio();
    file.extend(&appended);
    assert!(fixtures::has(&fixtures::inspect(&file, MP3), "Title"));
    assert_eq!(fixtures::sanitize(&file, MP3), fixtures::mp3_audio());
}

#[test]
fn an_unsynchronised_tag_is_decoded() {
    let mut body = vec![0u8];
    body.extend_from_slice(b"Big\xFFBand");
    let mut frame = b"TIT2".to_vec();
    frame.extend_from_slice(&(body.len() as u32).to_be_bytes());
    frame.extend_from_slice(&[0, 0]);
    frame.extend_from_slice(&body);

    let stored = fixtures::unsynchronise(&frame);
    let mut tag = b"ID3".to_vec();
    tag.extend_from_slice(&[3, 0, 0x80]);
    tag.extend_from_slice(&fixtures::syncsafe(stored.len()));
    tag.extend_from_slice(&stored);
    let mut file = tag;
    file.extend(fixtures::mp3_audio());

    let entries = fixtures::inspect(&file, MP3);
    assert!(entries.iter().any(|entry| entry.value == "Big\u{FF}Band"), "{entries:?}");
}

#[test]
fn lyrics3_and_the_id3v1_extension_are_removed() {
    let lyrics_body = b"LYRICSBEGININD0000310\r\nLYR0000210\r\nOld words\r\n";
    let mut file = fixtures::mp3_audio();
    file.extend_from_slice(lyrics_body);
    file.extend_from_slice(format!("{:06}", lyrics_body.len()).as_bytes());
    file.extend_from_slice(b"LYRICS200");
    let mut extended = b"TAG+".to_vec();
    extended.resize(227, 0);
    file.extend_from_slice(&extended);
    file.extend(fixtures::id3v1());

    assert_eq!(fixtures::sanitize(&file, MP3), fixtures::mp3_audio());
}

#[test]
fn untagged_audio_is_copied_unchanged() {
    let audio = fixtures::mp3_audio();
    assert!(fixtures::inspect(&audio, MP3).is_empty());
    assert_eq!(fixtures::sanitize(&audio, MP3), audio);
}

#[test]
fn malformed_tags_are_reported_as_errors() {
    let handler = &handlers()[0];
    assert!(handler.formats().contains(&MP3));

    let bad_size = b"ID3\x03\x00\x00\xFF\xFF\xFF\xFFdata".to_vec();
    assert!(
        fixtures::handler(MP3)
            .inspect(&metadata_here_core::Input {
                bytes: &bad_size,
                path: std::path::Path::new("a.mp3"),
                format: MP3,
                tools: &metadata_here_core::ExternalTools::none(),
            })
            .is_err()
    );

    let truncated = b"ID3\x03\x00\x00\x00\x00\x10\x00".to_vec();
    assert!(fixtures::try_sanitize(&truncated, MP3).is_err());

    let only_tags = fixtures::id3v2(&fixtures::id3_metadata_frames(), 0);
    assert!(fixtures::try_sanitize(&only_tags, MP3).is_err());
}

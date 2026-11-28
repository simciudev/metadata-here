mod fixtures;

use metadata_here_core::{Category, FileFormat};

const MKV: FileFormat = FileFormat::Mkv;

fn segment(data: &[u8]) -> (usize, usize) {
    let tops = fixtures::ebml_children(data, 0, data.len());
    let (_, start, end) = tops.into_iter().find(|(id, _, _)| *id == 0x1853_8067).expect("a Segment");
    (start, end)
}

fn segment_ids(data: &[u8]) -> Vec<u32> {
    let (start, end) = segment(data);
    fixtures::ebml_children(data, start, end).into_iter().map(|(id, _, _)| id).collect()
}

#[test]
fn inspect_reads_every_metadata_kind() {
    let entries = fixtures::inspect(&fixtures::mkv(), MKV);
    let names = fixtures::names(&entries);
    for expected in [
        "Title",
        "DateUTC",
        "MuxingApp",
        "WritingApp",
        "Track name",
        "ARTIST",
        "Attachment (poster.jpg, image/jpeg)",
        "Chapter at 0:00:00",
        "Subtitle track (S_TEXT/UTF8)",
    ] {
        assert!(names.iter().any(|name| name == expected), "{expected} missing from {names:?}");
    }
    let subtitle = entries.iter().find(|entry| entry.name.starts_with("Subtitle track")).expect("a subtitle track");
    assert_eq!(subtitle.category, Category::Embedded);
    let software = entries.iter().find(|entry| entry.name == "MuxingApp").expect("a muxing app");
    assert_eq!(software.category, Category::Software);
    assert_eq!(software.value, "libebml v1.4.4");
}

#[test]
fn sanitize_voids_metadata_elements_in_place() {
    let file = fixtures::mkv();
    let (cleaned, sanitized) = fixtures::sanitize_with(&file, MKV, &metadata_here_core::ExternalTools::none());
    assert_eq!(cleaned.len(), file.len(), "every element keeps its size");
    assert!(sanitized.notes.iter().any(|note| note.contains("subtitle track")), "{:?}", sanitized.notes);

    let after = segment_ids(&cleaned);
    assert!(!after.contains(&0x1254_C367), "Tags is gone");
    assert!(!after.contains(&0x1941_A469), "Attachments is gone");
    assert!(!after.contains(&0x1043_A770), "Chapters is gone");
    assert_eq!(after.iter().filter(|id| **id == 0xEC).count(), 3, "the removed elements became Void elements");

    let (start, end) = segment(&cleaned);
    let info = fixtures::ebml_children(&cleaned, start, end).into_iter().find(|(id, _, _)| *id == 0x1549_A966).expect("an Info");
    let info_children = fixtures::ebml_children(&cleaned, info.1, info.2);
    assert!(!info_children.iter().any(|(id, _, _)| *id == 0x7BA9), "the title is gone");
    assert!(!info_children.iter().any(|(id, _, _)| *id == 0x4461), "DateUTC is gone");
    let muxing = info_children.iter().find(|(id, _, _)| *id == 0x4D80).expect("a MuxingApp");
    assert_eq!(fixtures::ebml_text_at(&cleaned, muxing.1, muxing.2), "metadata");
    let writing = info_children.iter().find(|(id, _, _)| *id == 0x5741).expect("a WritingApp");
    assert_eq!(fixtures::ebml_text_at(&cleaned, writing.1, writing.2), "metadata");

    let track_names = fixtures::inspect(&cleaned, MKV);
    assert!(track_names.iter().all(|entry| !entry.name.starts_with("Track name")), "{track_names:?}");
}

#[test]
fn the_cluster_is_byte_identical() {
    let file = fixtures::mkv();
    let cleaned = fixtures::sanitize(&file, MKV);
    let cluster = fixtures::mkv_cluster();
    let offset = memchr_index(&file, &cluster).expect("the cluster");
    assert_eq!(&cleaned[offset..offset + cluster.len()], cluster.as_slice());
}

fn memchr_index(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|window| window == needle)
}

#[test]
fn webm_is_recognised() {
    let mut file = fixtures::mkv();
    let offset = memchr_index(&file, b"matroska").expect("the doc type");
    file[offset..offset + 8].copy_from_slice(b"webm\0\0\0\0");
    let sniffed = FileFormat::sniff(&file);
    assert!(matches!(sniffed, Some(FileFormat::Webm) | Some(FileFormat::Mkv)));
    assert!(!fixtures::inspect(&file, FileFormat::Webm).is_empty());
}

#[test]
fn malformed_ebml_is_rejected() {
    assert!(fixtures::try_sanitize(b"\x1A\x45\xDF\xA3", MKV).is_err());
    let mut truncated = fixtures::mkv();
    truncated.truncate(20);
    assert!(fixtures::try_sanitize(&truncated, MKV).is_err());
}

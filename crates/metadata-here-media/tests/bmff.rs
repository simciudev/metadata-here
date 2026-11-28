mod fixtures;

use metadata_here_core::{Category, FileFormat};

const MP4: FileFormat = FileFormat::Mp4;

fn moov_children(data: &[u8]) -> (usize, usize) {
    let (start, end) = fixtures::find_one(data, 0, data.len(), "moov").expect("a moov box");
    (start + 8, end)
}

#[test]
fn inspect_reads_itunes_quicktime_mdta_xmp_and_chapters() {
    let entries = fixtures::inspect(&fixtures::mp4(), MP4);
    let names = fixtures::names(&entries);
    for expected in [
        "Title",
        "Artist",
        "GPS location",
        "Cover art",
        "com.apple.quicktime.make",
        "com.apple.quicktime.location.ISO6709",
        "Software",
        "Chapter at 0:00:00",
        "Location (loci)",
        "CreatorTool",
        "DigitalSourceType",
        "Movie Creation time",
        "Track Modification time",
        "Media Creation time",
    ] {
        assert!(names.iter().any(|name| name == expected), "{expected} missing from {names:?}");
    }
    let location = entries.iter().find(|entry| entry.name == "GPS location").expect("a location");
    assert_eq!(location.category, Category::Location);
    let time = entries.iter().find(|entry| entry.name == "Movie Creation time").expect("a movie time");
    assert_eq!(time.category, Category::Time);
    assert_eq!(time.value, "2021-03-31 01:46:40 UTC");
    let ai = entries.iter().find(|entry| entry.name == "DigitalSourceType").expect("a source type");
    assert_eq!(ai.category, Category::Ai);
}

#[test]
fn sanitize_empties_metadata_boxes_without_moving_media() {
    let file = fixtures::mp4();
    let cleaned = fixtures::sanitize(&file, MP4);
    assert_eq!(cleaned.len(), file.len(), "no byte moves, so chunk offsets stay valid");
    assert!(fixtures::inspect(&cleaned, MP4).is_empty(), "{:?}", fixtures::names(&fixtures::inspect(&cleaned, MP4)));

    let (before, before_end) = moov_children(&file);
    let (after, after_end) = moov_children(&cleaned);
    assert_eq!(before, after, "the moov box keeps its size and position");
    assert_eq!(before_end, after_end);

    let metadata_boxes: Vec<(String, usize, usize)> =
        fixtures::mp4_boxes(&file, before, before_end).into_iter().filter(|(kind, _, _)| kind == "udta" || kind == "meta").collect();
    assert_eq!(metadata_boxes.len(), 3, "one udta and two meta boxes");
    for (kind, start, end) in metadata_boxes {
        assert_eq!(&cleaned[start + 4..start + 8], b"free", "the {kind} box is now free");
        assert_eq!(&cleaned[start + 8..end], vec![0u8; end - start - 8].as_slice(), "the {kind} payload is zeroed");
    }
    assert!(!fixtures::mp4_boxes(&cleaned, after, after_end).iter().any(|(kind, _, _)| kind == "udta" || kind == "meta"));

    let media = fixtures::mp4_media();
    let (_, mdat_start, _) = fixtures::mp4_boxes(&file, 0, file.len()).into_iter().find(|(kind, _, _)| kind == "mdat").expect("an mdat");
    let mdat_payload = mdat_start + 8;
    assert_eq!(&cleaned[mdat_payload..mdat_payload + media.len()], media.as_slice(), "media bytes are untouched");

    let (moov_start, moov_end) = moov_children(&cleaned);
    let trak = fixtures::find_one(&cleaned, moov_start, moov_end, "trak").expect("a trak");
    let tkhd = fixtures::find_one(&cleaned, trak.0 + 8, trak.1, "tkhd").expect("a tkhd");
    assert_eq!(&cleaned[tkhd.0 + 12..tkhd.0 + 20], &[0; 8], "the track creation and modification times are zeroed");
}

#[test]
fn the_xmp_uuid_box_becomes_free() {
    let file = fixtures::mp4();
    let cleaned = fixtures::sanitize(&file, MP4);
    let uuid = fixtures::find_one(&file, 0, file.len(), "uuid").expect("a uuid box");
    assert_eq!(&cleaned[uuid.0 + 4..uuid.0 + 8], b"free");
    assert_eq!(uuid.1 - uuid.0, fixtures::find_one(&cleaned, 0, cleaned.len(), "free").map(|(start, end)| end - start).unwrap());
}

#[test]
fn moov_before_mdat_is_handled() {
    let ftyp = fixtures::atom(b"ftyp", b"isom\0\0\x02\0isommp41");
    let media = fixtures::mp4_media();
    let moov = fixtures::bmff_moov(0);
    let mdat = fixtures::atom(b"mdat", &media);
    let file = fixtures::concat(&[ftyp, moov, mdat]);
    let cleaned = fixtures::sanitize(&file, MP4);
    assert!(fixtures::inspect(&cleaned, MP4).is_empty());
    let (_, mdat_start, _) =
        fixtures::mp4_boxes(&cleaned, 0, cleaned.len()).into_iter().find(|(kind, _, _)| kind == "mdat").expect("an mdat");
    assert_eq!(&cleaned[mdat_start + 8..mdat_start + 8 + media.len()], media.as_slice());
}

#[test]
fn a_c2pa_uuid_box_is_read_and_removed() {
    let ftyp = fixtures::atom(b"ftyp", b"isom\0\0\x02\0isommp41");
    let mut manifest = b"jumb".to_vec();
    manifest.extend_from_slice(b"http://cv.iptc.org/newscodes/digitalsourcetype/trainedAlgorithmicMedia\0");
    let uuid = fixtures::atom(b"uuid", &fixtures::concat(&[[0x11u8; 16].to_vec(), manifest]));
    let file = fixtures::concat(&[ftyp, uuid, fixtures::atom(b"mdat", &fixtures::mp4_media())]);

    let entries = fixtures::inspect(&file, MP4);
    assert!(entries.iter().any(|entry| entry.source == "C2PA"), "{entries:?}");
    assert!(entries.iter().any(|entry| entry.category == Category::Ai));
    let cleaned = fixtures::sanitize(&file, MP4);
    assert!(fixtures::inspect(&cleaned, MP4).is_empty());
    assert_eq!(cleaned.len(), file.len());
}

#[test]
fn malformed_boxes_are_rejected() {
    assert!(fixtures::try_sanitize(b"\0\0\0\x40ftypisom", MP4).is_err());
    let mut bad = fixtures::mp4();
    bad[0..4].copy_from_slice(&0xFFFF_FFF0u32.to_be_bytes());
    assert!(fixtures::try_sanitize(&bad, MP4).is_err());
}

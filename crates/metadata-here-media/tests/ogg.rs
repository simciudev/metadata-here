mod fixtures;

use metadata_here_core::{Category, FileFormat};

const OGG: FileFormat = FileFormat::Ogg;

#[test]
fn inspect_reads_vorbis_and_opus_comments() {
    let vorbis = fixtures::inspect(&fixtures::ogg_vorbis(), OGG);
    assert!(vorbis.iter().any(|entry| entry.name == "Artist" && entry.value == "Ada" && entry.source == "Vorbis"));
    let vendor = vorbis.iter().find(|entry| entry.name == "Vendor").expect("a vendor entry");
    assert_eq!(vendor.category, Category::Software);
    assert_eq!(vendor.value, "Xiph.Org libVorbis I 20200704");
    assert!(vorbis.iter().any(|entry| entry.name.starts_with("Cover art")));

    let opus = fixtures::inspect(&fixtures::ogg_opus(), OGG);
    assert!(opus.iter().any(|entry| entry.source == "Opus" && entry.name == "Artist"));
    assert!(opus.iter().any(|entry| entry.name == "Vendor" && entry.value == "libopus 1.4"));
}

#[test]
fn sanitize_rewrites_the_vorbis_comment_header() {
    let file = fixtures::ogg_vorbis();
    let cleaned = fixtures::sanitize(&file, OGG);
    let original = fixtures::ogg_pages(&file);
    let rebuilt = fixtures::ogg_pages(&cleaned);

    assert_eq!(rebuilt.pages.len(), original.pages.len());
    assert!(rebuilt.pages.iter().all(|page| fixtures::ogg_page_crc_ok(page)));
    assert_eq!(rebuilt.pages[0], original.pages[0], "the identification page is untouched");

    let header = fixtures::ogg_page_payloads(&rebuilt.pages[1]);
    assert_eq!(header[0], b"\x03vorbis\0\0\0\0\0\0\0\0\x01");
    assert_eq!(header[1], fixtures::vorbis_setup());

    for (before, after) in original.pages[2..].iter().zip(&rebuilt.pages[2..]) {
        assert_eq!(fixtures::ogg_page_payloads(before), fixtures::ogg_page_payloads(after), "audio payloads are identical");
        assert_eq!(before[6..14], after[6..14], "granule positions are preserved");
    }

    assert!(fixtures::inspect(&cleaned, OGG).is_empty());
    assert_eq!(FileFormat::sniff(&cleaned), Some(OGG));
}

#[test]
fn sanitize_rewrites_the_opus_comment_header() {
    let file = fixtures::ogg_opus();
    let cleaned = fixtures::sanitize(&file, OGG);
    let rebuilt = fixtures::ogg_pages(&cleaned);

    assert!(rebuilt.pages.iter().all(|page| fixtures::ogg_page_crc_ok(page)));
    let header = fixtures::ogg_page_payloads(&rebuilt.pages[1]);
    assert_eq!(header[0], b"OpusTags\0\0\0\0\0\0\0\0");
    assert!(fixtures::inspect(&cleaned, OGG).is_empty());
    assert_eq!(fixtures::ogg_pages(&file).pages.len(), rebuilt.pages.len());
}

#[test]
fn a_second_logical_stream_keeps_its_comments_with_a_note() {
    let mut file = fixtures::ogg_vorbis();
    let mut second = Vec::new();
    second.extend(fixtures::ogg_page(fixtures::OPUS_SERIAL, 0, 0x02, 0, &[&fixtures::opus_ident()]));
    second.extend(fixtures::ogg_page(fixtures::OPUS_SERIAL, 1, 0x00, 0, &[&fixtures::opus_comment_packet()]));
    file.extend(second);

    let (cleaned, sanitized) = fixtures::sanitize_with(&file, OGG, &metadata_here_core::ExternalTools::none());
    assert!(sanitized.notes.iter().any(|note| note.contains("further logical stream")), "{:?}", sanitized.notes);
    let remaining = fixtures::inspect(&cleaned, OGG);
    assert!(remaining.iter().all(|entry| entry.source == "Opus"), "{remaining:?}");
    assert!(remaining.iter().any(|entry| entry.name == "Artist"));
}

#[test]
fn comment_headers_that_grow_still_renumber_later_pages() {
    let mut pages: Vec<Vec<u8>> = Vec::new();
    pages.push(fixtures::ogg_page(fixtures::VORBIS_SERIAL, 0, 0x02, 0, &[&fixtures::vorbis_ident()]));
    let long_vendor = "x".repeat(300);
    let mut comment = b"\x03vorbis".to_vec();
    comment.extend(fixtures::vorbis_comment(&long_vendor, &[("TITLE", "Secret")]));
    comment.push(0x01);
    pages.push(fixtures::ogg_page(fixtures::VORBIS_SERIAL, 1, 0x00, 0, &[&comment]));
    pages.push(fixtures::ogg_page(fixtures::VORBIS_SERIAL, 2, 0x00, 0, &[&fixtures::vorbis_setup()]));
    pages.push(fixtures::ogg_page(fixtures::VORBIS_SERIAL, 3, 0x00, 4096, &[&[0x33; 100]]));
    let file = fixtures::concat(&pages);

    let cleaned = fixtures::sanitize(&file, OGG);
    let rebuilt = fixtures::ogg_pages(&cleaned);
    assert_eq!(rebuilt.pages.len(), 3, "comment and setup now share one page");
    assert!(rebuilt.pages.iter().all(|page| fixtures::ogg_page_crc_ok(page)));
    let sequences: Vec<u8> = rebuilt.pages.iter().map(|page| page[18]).collect();
    assert_eq!(sequences, vec![0, 1, 2]);
    assert_eq!(fixtures::ogg_page_payloads(&rebuilt.pages[2]), vec![vec![0x33; 100]]);
    assert!(fixtures::inspect(&cleaned, OGG).is_empty());
}

#[test]
fn malformed_pages_are_rejected() {
    assert!(fixtures::try_sanitize(b"OggS", OGG).is_err());
    assert!(fixtures::try_sanitize(b"OggS\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\x05", OGG).is_err());
    let mut trailing = fixtures::ogg_vorbis();
    trailing.extend_from_slice(b"OggS\x00\x00");
    assert!(fixtures::try_sanitize(&trailing, OGG).is_err());
}

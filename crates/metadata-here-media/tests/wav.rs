mod fixtures;

use metadata_here_core::{Category, FileFormat};

const WAV: FileFormat = FileFormat::Wav;

#[test]
fn inspect_reads_info_and_broadcast_metadata() {
    let entries = fixtures::inspect(&fixtures::wav(), WAV);
    let names = fixtures::names(&entries);
    for expected in ["Artist", "Title", "Software", "Description", "Originator", "Origination date"] {
        assert!(names.iter().any(|name| name == expected), "{expected} missing from {names:?}");
    }
    let originator = entries.iter().find(|entry| entry.name == "Originator").expect("an originator entry");
    assert_eq!(originator.value, "Ada");
    assert_eq!(originator.category, Category::Author);
    let date = entries.iter().find(|entry| entry.name == "Origination date").expect("an origination date");
    assert_eq!(date.category, Category::Time);
}

#[test]
fn sanitize_keeps_only_fmt_and_data() {
    let file = fixtures::wav();
    let cleaned = fixtures::sanitize(&file, WAV);
    assert!(fixtures::inspect(&cleaned, WAV).is_empty());
    assert_eq!(FileFormat::sniff(&cleaned), Some(WAV));

    let chunks = fixtures::wav_chunks(&cleaned);
    let kinds: Vec<&str> = chunks.iter().map(|(kind, _, _)| kind.as_str()).collect();
    assert_eq!(kinds, vec!["fmt ", "data"]);
    let (_, data_start, data_end) = chunks[1];
    assert_eq!(&cleaned[data_start..data_end], fixtures::wav_samples());

    let riff_size = u32::from_le_bytes(cleaned[4..8].try_into().unwrap()) as usize;
    assert_eq!(riff_size + 8, cleaned.len());
}

#[test]
fn info_and_xmp_chunks_are_read() {
    let mut body = b"WAVE".to_vec();
    body.extend(fixtures::riff_chunk(b"LIST", &fixtures::wav_info()));
    body.extend(fixtures::riff_chunk(b"_PMX", &fixtures::xmp_packet()));
    body.extend(fixtures::riff_chunk(b"data", &fixtures::wav_samples()));
    let mut file = b"RIFF".to_vec();
    file.extend_from_slice(&(body.len() as u32).to_le_bytes());
    file.extend(body);
    let entries = fixtures::inspect(&file, WAV);
    assert!(entries.iter().any(|entry| entry.name == "CreatorTool"), "{entries:?}");
    assert!(fixtures::inspect(&fixtures::sanitize(&file, WAV), WAV).is_empty());
}

#[test]
fn malformed_riff_files_are_rejected() {
    assert!(fixtures::try_sanitize(b"RIFF\x04\x00\x00\x00WAVE", WAV).is_err());
    assert!(fixtures::try_sanitize(b"RIFF\x08\x00\x00\x00AVI ", WAV).is_err());
    let mut truncated = fixtures::wav();
    truncated.truncate(30);
    assert!(fixtures::try_sanitize(&truncated, WAV).is_err());
}

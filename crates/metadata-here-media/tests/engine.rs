mod fixtures;

use std::fs;

use metadata_here_core::{CleanOptions, Engine, FileFormat, Status};

fn clean(name: &str, bytes: &[u8]) -> metadata_here_core::CleanReport {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let original = dir.path().join(name);
    fs::write(&original, bytes).expect("the fixture is written");
    let engine = Engine::builder().handlers(metadata_here_media::handlers()).build();
    engine.clean(&original, &CleanOptions::default()).expect("the file is cleaned")
}

fn assert_passed(name: &str, bytes: &[u8], format: FileFormat) {
    let report = clean(name, bytes);
    assert_eq!(report.format, format);
    assert_eq!(report.status, Status::Passed, "{name} is not fully clean: {:?} {:?}", report.remaining, report.notes);
    assert!(!report.removed.is_empty(), "{name} reported nothing removed");
    assert!(report.ai.c2pa == metadata_here_core::C2paStatus::Absent || report.ai.c2pa == metadata_here_core::C2paStatus::Present);
}

#[test]
fn every_media_format_has_a_handler() {
    let covered: Vec<FileFormat> = metadata_here_media::handlers().iter().flat_map(|handler| handler.formats().to_vec()).collect();
    for format in [
        FileFormat::Mp3,
        FileFormat::Flac,
        FileFormat::Ogg,
        FileFormat::Wav,
        FileFormat::Mp4,
        FileFormat::Mov,
        FileFormat::M4a,
        FileFormat::Mkv,
        FileFormat::Webm,
    ] {
        assert!(covered.contains(&format), "{format} has no handler");
    }
}

#[test]
fn the_engine_cleans_audio_and_video_to_a_verified_pass() {
    assert_passed("song.mp3", &fixtures::mp3(), FileFormat::Mp3);
    assert_passed("album.flac", &fixtures::flac(), FileFormat::Flac);
    assert_passed("voice.ogg", &fixtures::ogg_vorbis(), FileFormat::Ogg);
    assert_passed("speech.opus", &fixtures::ogg_opus(), FileFormat::Ogg);
    assert_passed("take.wav", &fixtures::wav(), FileFormat::Wav);
    assert_passed("clip.mp4", &fixtures::mp4(), FileFormat::Mp4);
}

#[test]
fn a_subtitle_track_without_ffmpeg_leaves_the_report_partial() {
    let report = clean("film.mkv", &fixtures::mkv());
    assert_eq!(report.status, Status::Partial);
    assert!(report.remaining.iter().any(|entry| entry.name.starts_with("Subtitle track")), "{:?}", report.remaining);
    assert!(report.notes.iter().any(|note| note.contains("install ffmpeg")), "{:?}", report.notes);
}

#[test]
fn the_engine_reads_ai_declarations_from_media_metadata() {
    let report = clean("generated.mp4", &fixtures::mp4());
    assert_eq!(report.ai.verdict, metadata_here_core::AiVerdict::Generated);
    assert!(report.ai.signals.iter().any(|signal| signal.detail.contains("trainedAlgorithmicMedia")));
}

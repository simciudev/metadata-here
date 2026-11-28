//! Checks against real files, made and decoded with a local ffmpeg.
//!
//! These run only when `METADATA_HERE_FFMPEG` names an ffmpeg binary, because the
//! crate itself never requires one.

mod fixtures;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use metadata_here_core::{CleanOptions, Engine, ExternalTools, Status};

fn ffmpeg() -> Option<PathBuf> {
    std::env::var_os("METADATA_HERE_FFMPEG").map(PathBuf::from).filter(|path| path.is_file())
}

fn run(ffmpeg: &Path, args: &[&str]) -> std::process::Output {
    Command::new(ffmpeg).args(args).output().expect("ffmpeg runs")
}

fn make(ffmpeg: &Path, dir: &Path, name: &str, args: &[&str]) {
    let mut all: Vec<&str> = vec!["-nostdin", "-y", "-loglevel", "error"];
    all.extend_from_slice(args);
    let output = PathBuf::from(dir).join(name);
    let path = output.to_str().expect("a utf-8 path").to_string();
    all.push(&path);
    let result = run(ffmpeg, &all);
    assert!(result.status.success(), "ffmpeg could not make {name}: {}", String::from_utf8_lossy(&result.stderr));
    assert!(fs::metadata(&output).map(|meta| meta.len() > 0).unwrap_or(false));
}

fn subtitle(dir: &Path) -> String {
    let path = dir.join("subtitle.srt");
    fs::write(&path, "1\n00:00:00,000 --> 00:00:01,000\nHidden line\n").expect("the subtitle is written");
    path.to_str().expect("a utf-8 path").to_string()
}

fn decodes(ffmpeg: &Path, file: &Path) -> Result<(), String> {
    let output = run(ffmpeg, &["-v", "error", "-i", file.to_str().expect("a utf-8 path"), "-f", "null", "-"]);
    if output.status.success() && output.stderr.is_empty() { Ok(()) } else { Err(String::from_utf8_lossy(&output.stderr).into_owned()) }
}

fn streams(ffmpeg: &Path, file: &Path) -> Vec<String> {
    let probe = ffmpeg.with_file_name(if cfg!(windows) { "ffprobe.exe" } else { "ffprobe" });
    let output =
        run(&probe, &["-v", "error", "-show_entries", "stream=codec_type", "-of", "csv=p=0", file.to_str().expect("a utf-8 path")]);
    String::from_utf8_lossy(&output.stdout).lines().map(|line| line.trim().to_string()).filter(|line| !line.is_empty()).collect()
}

fn clean(file: &Path, tools: &ExternalTools) -> metadata_here_core::CleanReport {
    Engine::builder()
        .handlers(metadata_here_media::handlers())
        .tools(tools.clone())
        .build()
        .clean(file, &CleanOptions::default())
        .expect("cleaning succeeds")
}

#[test]
fn real_files_survive_a_clean_and_still_decode() {
    let Some(ffmpeg) = ffmpeg() else {
        return;
    };
    let dir = tempfile::tempdir().expect("a temporary folder");
    let source = dir.path().to_path_buf();
    let subtitle = subtitle(&source);
    let cases: Vec<(&str, Vec<&str>)> = vec![
        ("take.wav", vec!["-f", "lavfi", "-i", "sine=frequency=440:duration=1", "-c:a", "pcm_s16le", "-metadata", "artist=Ada"]),
        (
            "song.mp3",
            vec![
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=1",
                "-c:a",
                "libmp3lame",
                "-metadata",
                "title=Secret",
                "-metadata",
                "artist=Ada",
            ],
        ),
        ("album.flac", vec!["-f", "lavfi", "-i", "sine=frequency=440:duration=1", "-c:a", "flac", "-metadata", "artist=Ada"]),
        ("voice.ogg", vec!["-f", "lavfi", "-i", "sine=frequency=440:duration=1", "-c:a", "libvorbis", "-metadata", "artist=Ada"]),
        ("speech.opus", vec!["-f", "lavfi", "-i", "sine=frequency=440:duration=1", "-c:a", "libopus", "-metadata", "artist=Ada"]),
        (
            "clip.mp4",
            vec![
                "-f",
                "lavfi",
                "-i",
                "testsrc=size=64x64:rate=10:duration=1",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=1",
                "-c:v",
                "libx264",
                "-c:a",
                "aac",
                "-metadata",
                "title=Secret",
                "-metadata",
                "location=+52.2297+021.0122/",
            ],
        ),
        (
            "track.m4a",
            vec![
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=1",
                "-c:a",
                "aac",
                "-metadata",
                "artist=Ada",
                "-metadata",
                "title=Secret",
            ],
        ),
        (
            "movie.mov",
            vec![
                "-f",
                "lavfi",
                "-i",
                "testsrc=size=64x64:rate=10:duration=1",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=1",
                "-c:v",
                "libx264",
                "-c:a",
                "aac",
                "-metadata",
                "title=Secret",
                "-metadata",
                "location=+52.2297+021.0122/",
            ],
        ),
        (
            "movie.mkv",
            vec![
                "-f",
                "lavfi",
                "-i",
                "testsrc=size=64x64:rate=10:duration=1",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=1",
                "-c:v",
                "libx264",
                "-c:a",
                "aac",
                "-metadata",
                "title=Secret",
            ],
        ),
    ];
    for (name, args) in &cases {
        make(&ffmpeg, &source, name, args);
    }
    let with_subtitles = vec![
        (
            "subs.mp4",
            vec![
                "-f",
                "lavfi",
                "-i",
                "testsrc=size=64x64:rate=10:duration=1",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=1",
                "-i",
                &subtitle,
                "-map",
                "0:v",
                "-map",
                "1:a",
                "-map",
                "2:s",
                "-c:v",
                "libx264",
                "-c:a",
                "aac",
                "-c:s",
                "mov_text",
            ],
        ),
        (
            "subs.mkv",
            vec![
                "-f",
                "lavfi",
                "-i",
                "testsrc=size=64x64:rate=10:duration=1",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=1",
                "-i",
                &subtitle,
                "-map",
                "0:v",
                "-map",
                "1:a",
                "-map",
                "2:s",
                "-c:v",
                "libx264",
                "-c:a",
                "aac",
                "-c:s",
                "srt",
            ],
        ),
    ];
    for (name, args) in &with_subtitles {
        make(&ffmpeg, &source, name, args);
    }

    let without_tools = ExternalTools::none();
    for (name, _) in cases.iter().chain(with_subtitles.iter()) {
        let found =
            Engine::builder().handlers(metadata_here_media::handlers()).build().inspect(&source.join(name)).expect("inspecting succeeds");
        assert!(!found.entries.is_empty(), "{name} should carry metadata before cleaning");
    }
    for (name, _) in &cases {
        let report = clean(&source.join(name), &without_tools);
        assert_eq!(report.status, Status::Passed, "{name}: {:?} {:?}", report.remaining, report.notes);
        let cleaned = source.join(&report.output.name);
        assert!(cleaned.is_file(), "{name} produced no output");
        decodes(&ffmpeg, &cleaned).unwrap_or_else(|error| panic!("{name} does not decode after cleaning: {error}"));
        assert!(!streams(&ffmpeg, &cleaned).iter().any(|kind| kind == "subtitle"), "{name} keeps a subtitle stream");
    }

    for (name, _) in &with_subtitles {
        let kept = clean(&source.join(name), &without_tools);
        assert_eq!(kept.status, Status::Partial, "{name} should keep its subtitle track without ffmpeg: {:?}", kept.notes);
        assert!(kept.notes.iter().any(|note| note.contains("install ffmpeg")), "{:?}", kept.notes);

        let remuxed = clean(&source.join(name), &fixtures::tools_with_ffmpeg(ffmpeg.clone()));
        assert_eq!(remuxed.status, Status::Passed, "{name} with ffmpeg: {:?} {:?}", remuxed.remaining, remuxed.notes);
        assert!(remuxed.notes.iter().any(|note| note.contains("remux")), "{:?}", remuxed.notes);
        let cleaned = source.join(&remuxed.output.name);
        decodes(&ffmpeg, &cleaned).unwrap_or_else(|error| panic!("{name} does not decode after the remux: {error}"));
        assert!(!streams(&ffmpeg, &cleaned).iter().any(|kind| kind == "subtitle"), "{name} keeps its subtitle stream after a remux");
    }
}

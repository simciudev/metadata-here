//! Optional ffmpeg remux for streams that only a remux can remove.

use std::fs::File;
use std::process::{Command, Stdio};

use memmap2::Mmap;
use metadata_here_core::{Input, Result};

/// Streams that survive the native pass because dropping them would move media data.
#[derive(Debug, Default)]
pub(crate) struct Extras {
    pub(crate) data: usize,
    pub(crate) subtitle: usize,
}

impl Extras {
    pub(crate) fn total(&self) -> usize {
        self.data + self.subtitle
    }

    pub(crate) fn describe(&self) -> String {
        let mut parts = Vec::new();
        if self.data > 0 {
            parts.push(format!("{} data track{}", self.data, plural(self.data)));
        }
        if self.subtitle > 0 {
            parts.push(format!("{} subtitle track{}", self.subtitle, plural(self.subtitle)));
        }
        parts.join(" and ")
    }

    pub(crate) fn advice(&self) -> String {
        format!("{} kept: install ffmpeg to remove them.", self.describe())
    }
}

pub(crate) fn plural(count: usize) -> &'static str {
    if count == 1 { "" } else { "s" }
}

/// A remuxed copy of the input, kept on disk only while it is being written out.
pub(crate) struct Remuxed {
    _path: tempfile::TempPath,
    pub(crate) bytes: Mmap,
}

/// Copies every audio and video stream into a fresh container with ffmpeg.
///
/// Returns `None` when ffmpeg is not available or declines the file, so the
/// caller can keep the extra streams and say so in a note.
pub(crate) fn run(input: &Input<'_>) -> Result<Option<Remuxed>> {
    let Some(ffmpeg) = input.tools.ffmpeg.as_ref() else {
        return Ok(None);
    };
    let extension = input.path.extension().and_then(|ext| ext.to_str()).unwrap_or("bin");
    let path = tempfile::Builder::new()
        .prefix("metadata-here-remux-")
        .suffix(&format!(".{extension}"))
        .tempfile_in(std::env::temp_dir())?
        .into_temp_path();
    std::fs::remove_file(&path)?;

    let status = Command::new(ffmpeg)
        .args(["-nostdin", "-y", "-loglevel", "error"])
        .arg("-i")
        .arg(input.path)
        .args(["-map", "0:v?", "-map", "0:a?", "-map_metadata", "-1", "-map_chapters", "-1", "-c", "copy"])
        .args(["-fflags", "+bitexact", "-flags:v", "+bitexact", "-flags:a", "+bitexact"])
        .arg(&path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    if !status.success() || std::fs::metadata(&path).map(|meta| meta.len() == 0).unwrap_or(true) {
        return Ok(None);
    }

    let file = File::open(&path)?;
    // SAFETY: the file is private to this call and is not written while it is mapped.
    let bytes = unsafe { Mmap::map(&file)? };
    Ok(Some(Remuxed { _path: path, bytes }))
}

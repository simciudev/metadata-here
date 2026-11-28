//! MP3: ID3v1, ID3v2 and APE tags, Lyrics3, and the audio frames between them.
//!
//! The Xing or LAME header inside the first MPEG frame is kept: decoders need
//! it for gapless playback and seeking, and it holds no personal data, so it is
//! neither removed nor reported.

use std::ops::Range;

use metadata_here_core::{Entry, Error, FileFormat, FormatHandler, Input, Result, SanitizeOptions, Sanitized};

use crate::{ape, id3, id3v1, lyrics3};

pub struct Mp3Handler;

impl FormatHandler for Mp3Handler {
    fn name(&self) -> &'static str {
        "mp3"
    }

    fn formats(&self) -> &'static [FileFormat] {
        &[FileFormat::Mp3]
    }

    fn inspect(&self, input: &Input<'_>) -> Result<Vec<Entry>> {
        Ok(layout(input.bytes, input.format)?.entries)
    }

    fn sanitize(&self, input: &Input<'_>, out: &mut dyn std::io::Write, _: &SanitizeOptions) -> Result<Sanitized> {
        let found = layout(input.bytes, input.format)?;
        out.write_all(&input.bytes[found.audio])?;
        Ok(Sanitized::default())
    }
}

struct Layout {
    audio: Range<usize>,
    entries: Vec<Entry>,
}

fn layout(data: &[u8], format: FileFormat) -> Result<Layout> {
    let mut entries = Vec::new();
    let mut audio_start = 0;
    while let Some(tag) = id3::tag_at(data, audio_start, format)? {
        entries.extend(tag.entries);
        audio_start = tag.end;
    }

    let mut audio_end = data.len();
    loop {
        let previous = audio_end;
        if id3v1::present(data, audio_end) {
            audio_end -= id3v1::TAG_LEN;
            entries.extend(id3v1::numbered_entries(data, previous));
            let extended = audio_end - id3v1::EXTENDED_LEN;
            if audio_end >= id3v1::EXTENDED_LEN && id3v1::extended_present(data, extended) {
                entries.extend(id3v1::extended_entries(data, extended));
                audio_end = extended;
            }
        } else if let Some(start) = lyrics3::start_of_tag(data, audio_end) {
            entries.extend(lyrics3::entries(data, start, audio_end));
            audio_end = start;
        } else if let Some(tag) = ape::tag_ending_at(data, audio_end, format)? {
            entries.extend(tag.entries);
            audio_end = tag.start;
        } else if let Some(tag) = id3::appended_at(data, audio_end, format)? {
            entries.extend(tag.entries);
            audio_end = tag.start;
        }
        if audio_end == previous {
            break;
        }
    }

    if audio_start >= audio_end {
        return Err(Error::malformed(format, "the file holds metadata tags but no audio"));
    }
    Ok(Layout { audio: audio_start..audio_end, entries })
}

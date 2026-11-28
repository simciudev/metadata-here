//! WAV: RIFF chunks in front of the sample data.

use std::io::Write;

use metadata_here_core::{Category, Entry, Error, FileFormat, FormatHandler, Input, Result, SanitizeOptions, Sanitized};

use crate::{embedded, id3, read, text};

/// Chunks kept because removing them would change the audio: `fmt ` and
/// `data` carry it, `fact` counts samples for compressed formats, and `cue `
/// and `smpl` describe loop points and markers inside the sample data.
const STRUCTURAL: [&[u8; 4]; 5] = [b"fmt ", b"data", b"fact", b"cue ", b"smpl"];
pub struct WavHandler;

impl FormatHandler for WavHandler {
    fn name(&self) -> &'static str {
        "wav"
    }

    fn formats(&self) -> &'static [FileFormat] {
        &[FileFormat::Wav]
    }

    fn inspect(&self, input: &Input<'_>) -> Result<Vec<Entry>> {
        Ok(chunks(input.bytes, input.format)?.into_iter().flat_map(|chunk| entries_of(&chunk, input.bytes)).collect())
    }

    fn sanitize(&self, input: &Input<'_>, out: &mut dyn Write, _: &SanitizeOptions) -> Result<Sanitized> {
        let found = chunks(input.bytes, input.format)?;
        let kept: Vec<&Chunk> = found.iter().filter(|chunk| is_structural(chunk.id)).collect();
        if kept.is_empty() {
            return Err(Error::malformed(input.format, "the file has no fmt or data chunk"));
        }
        let body: usize = 4 + kept.iter().map(|chunk| 8 + chunk.len + chunk.len % 2).sum::<usize>();
        let size = u32::try_from(body).map_err(|_| Error::malformed(input.format, "the cleaned WAV would exceed 4 GB"))?;
        out.write_all(b"RIFF")?;
        out.write_all(&size.to_le_bytes())?;
        out.write_all(b"WAVE")?;
        for chunk in kept {
            out.write_all(&chunk.id)?;
            out.write_all(&(chunk.len as u32).to_le_bytes())?;
            out.write_all(&input.bytes[chunk.body.clone()])?;
            if chunk.len % 2 == 1 {
                out.write_all(&[0])?;
            }
        }
        Ok(Sanitized::default())
    }
}

struct Chunk {
    id: [u8; 4],
    body: std::ops::Range<usize>,
    len: usize,
}

fn is_structural(id: [u8; 4]) -> bool {
    STRUCTURAL.iter().any(|known| **known == id)
}

fn chunks(data: &[u8], format: FileFormat) -> Result<Vec<Chunk>> {
    match read::bytes(data, 0, 4) {
        Some(b"RF64") | Some(b"BW64") => return Err(Error::malformed(format, "RF64 files are not supported yet")),
        Some(b"RIFF") => {}
        _ => return Err(Error::malformed(format, "missing RIFF header")),
    }
    if read::bytes(data, 8, 4) != Some(&b"WAVE"[..]) {
        return Err(Error::malformed(format, "a RIFF file that is not WAVE (RF64 is not supported yet)"));
    }
    let mut found = Vec::new();
    let mut at = 12;
    while at + 8 <= data.len() {
        let id: [u8; 4] = read::array(data, at).ok_or_else(|| Error::malformed(format, "a WAV chunk header is cut short"))?;
        let len = read::u32_le(data, at + 4).unwrap_or_default() as usize;
        let body = at + 8..at + 8 + len;
        if body.end > data.len() {
            if &id == b"data" {
                found.push(Chunk { id, body: at + 8..data.len(), len: data.len() - (at + 8) });
            }
            break;
        }
        found.push(Chunk { id, body: body.clone(), len });
        at = body.end + len % 2;
    }
    Ok(found)
}

fn entries_of(chunk: &Chunk, data: &[u8]) -> Vec<Entry> {
    let body = &data[chunk.body.clone()];
    match &chunk.id {
        b"LIST" => info_entries(body),
        b"id3 " | b"ID3 " => id3::tag_body(body).unwrap_or_default(),
        b"_PMX" => embedded::xmp(body),
        b"bext" => bext_entries(body),
        b"DISP" => match text::printable(body.get(4..).unwrap_or_default()) {
            Some(title) => vec![Entry::new("WAV", "Title", title)],
            None => vec![Entry::binary("WAV", "DISP chunk", body.len())],
        },
        b"iXML" => vec![Entry::new("WAV", "iXML document", text::utf8(body))],
        b"axml" => vec![Entry::binary("WAV", "axml chunk", body.len()).with_category(Category::Embedded)],
        b"cart" => vec![Entry::binary("WAV", "cart chunk", body.len())],
        b"umid" => vec![Entry::binary("WAV", "umid chunk", body.len()).with_category(Category::Device)],
        b"fmt " | b"data" | b"fact" | b"cue " | b"smpl" => Vec::new(),
        _ => vec![Entry::binary("WAV", format!("Unknown chunk {}", text::latin1(&chunk.id)), body.len())],
    }
}

fn info_entries(body: &[u8]) -> Vec<Entry> {
    if read::bytes(body, 0, 4) != Some(&b"INFO"[..]) {
        return vec![Entry::binary("RIFF-INFO", "LIST chunk", body.len())];
    }
    let mut entries = Vec::new();
    let mut at = 4;
    while let Some(id) = read::array::<4>(body, at) {
        let Some(len) = read::u32_le(body, at + 4).map(|len| len as usize) else {
            break;
        };
        let Some(value) = read::bytes(body, at + 8, len) else {
            break;
        };
        let value = text::latin1(text::until_nul(value)).trim().to_string();
        if !value.is_empty() {
            entries.push(Entry::new("RIFF-INFO", info_label(&id), value));
        }
        at += 8 + len + len % 2;
    }
    entries
}

fn info_label(id: &[u8; 4]) -> String {
    let label = match id {
        b"IART" => "Artist",
        b"INAM" => "Title",
        b"ICMT" => "Comment",
        b"ISFT" => "Software",
        b"ICRD" => "Creation date",
        b"IENG" => "Engineer",
        b"ICOP" => "Copyright",
        b"IGNR" => "Genre",
        b"IPRD" => "Album",
        b"ITRK" | b"IPRT" => "Track number",
        b"ISBJ" => "Subject",
        b"IKEY" => "Keywords",
        b"ISRC" => "Source",
        b"ICMS" => "Commissioned by",
        b"ITCH" => "Technician",
        b"ILNG" => "Language",
        other => return text::latin1(other),
    };
    label.to_string()
}

fn bext_entries(body: &[u8]) -> Vec<Entry> {
    let field = |range: std::ops::Range<usize>| {
        text::latin1(text::until_nul(read::bytes(body, range.start, range.len()).unwrap_or_default())).trim().to_string()
    };
    let mut entries = vec![Entry::binary("WAV", "Broadcast extension (bext)", body.len()).with_category(Category::Description)];
    for (name, value) in [
        ("Description", field(0..256)),
        ("Originator", field(256..288)),
        ("Originator reference", field(288..320)),
        ("Origination date", field(320..330)),
        ("Origination time", field(330..338)),
        ("Coding history", field(602..body.len().min(602 + 65_536))),
    ] {
        if value.is_empty() {
            continue;
        }
        let entry = Entry::new("WAV", name, value);
        let entry = match name {
            "Origination date" | "Origination time" => entry.with_category(Category::Time),
            "Originator" | "Originator reference" => entry.with_category(Category::Author),
            _ => entry,
        };
        entries.push(entry);
    }
    entries
}

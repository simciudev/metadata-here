//! FLAC: metadata blocks in front of the audio frames.

use metadata_here_core::{Category, Entry, Error, FileFormat, FormatHandler, Input, Result, SanitizeOptions, Sanitized};

use crate::{id3, read, vorbis};

const MAGIC: &[u8; 4] = b"fLaC";
const STREAMINFO: u8 = 0;
const PADDING: u8 = 1;
const APPLICATION: u8 = 2;
const SEEKTABLE: u8 = 3;
const VORBIS_COMMENT: u8 = 4;
const CUESHEET: u8 = 5;
const PICTURE: u8 = 6;

pub struct FlacHandler;

impl FormatHandler for FlacHandler {
    fn name(&self) -> &'static str {
        "flac"
    }

    fn formats(&self) -> &'static [FileFormat] {
        &[FileFormat::Flac]
    }

    fn inspect(&self, input: &Input<'_>) -> Result<Vec<Entry>> {
        let found = blocks(input.bytes, input.format)?;
        let mut entries = found.tags;
        entries.extend(entries_of(&found.blocks));
        Ok(entries)
    }

    fn sanitize(&self, input: &Input<'_>, out: &mut dyn std::io::Write, _: &SanitizeOptions) -> Result<Sanitized> {
        let found = blocks(input.bytes, input.format)?;
        let kept: Vec<&Block> = found.blocks.iter().filter(|block| is_structural(block.kind)).collect();
        if kept.is_empty() {
            return Err(Error::malformed(input.format, "the FLAC header has no STREAMINFO block"));
        }
        out.write_all(MAGIC)?;
        for (index, block) in kept.iter().enumerate() {
            let last = u8::from(index + 1 == kept.len()) << 7;
            out.write_all(&[last | block.kind])?;
            out.write_all(&(block.body.len() as u32).to_be_bytes()[1..])?;
            out.write_all(block.body)?;
        }
        out.write_all(&input.bytes[found.audio_at..])?;
        Ok(Sanitized::default())
    }
}

struct Block<'a> {
    kind: u8,
    body: &'a [u8],
}

fn is_structural(kind: u8) -> bool {
    kind == STREAMINFO || kind == SEEKTABLE
}

struct Blocks<'a> {
    audio_at: usize,
    blocks: Vec<Block<'a>>,
    tags: Vec<Entry>,
}

fn blocks(data: &[u8], format: FileFormat) -> Result<Blocks<'_>> {
    let mut at = 0;
    let mut tags = Vec::new();
    let mut skipped_tags = false;
    while let Some(tag) = id3::tag_at(data, at, format)? {
        tags.extend(tag.entries);
        at = tag.end;
        skipped_tags = true;
    }
    if read::bytes(data, at, 4) != Some(&MAGIC[..]) {
        return Err(Error::malformed(format, if skipped_tags { "no FLAC stream after the ID3v2 tag" } else { "missing fLaC header" }));
    }
    at += 4;
    let mut found = Vec::new();
    loop {
        let Some(header) = read::bytes(data, at, 4) else {
            return Err(Error::malformed(format, "the FLAC header ends inside a metadata block header"));
        };
        let kind = header[0] & 0x7F;
        let len = usize::from(header[1]) << 16 | usize::from(header[2]) << 8 | usize::from(header[3]);
        let body = read::bytes(data, at + 4, len)
            .ok_or_else(|| Error::malformed(format, "a FLAC metadata block runs past the end of the file"))?;
        found.push(Block { kind, body });
        at += 4 + len;
        if header[0] & 0x80 != 0 {
            break;
        }
    }
    if found.first().map(|block| block.kind) != Some(STREAMINFO) {
        return Err(Error::malformed(format, "the first FLAC metadata block is not STREAMINFO"));
    }
    Ok(Blocks { audio_at: at, blocks: found, tags })
}

fn entries_of(blocks: &[Block<'_>]) -> Vec<Entry> {
    blocks.iter().flat_map(block_entries).collect()
}

fn block_entries(block: &Block<'_>) -> Vec<Entry> {
    match block.kind {
        VORBIS_COMMENT => vorbis::parse(block.body).map(|comments| comments.entries("Vorbis")).unwrap_or_default(),
        STREAMINFO | SEEKTABLE => Vec::new(),
        PICTURE => {
            let mime_len = read::u32_be(block.body, 4).map(|len| len as usize).unwrap_or_default();
            let mime = read::bytes(block.body, 8, mime_len).map(crate::text::utf8).unwrap_or_default();
            let label = if mime.is_empty() { "Picture".to_string() } else { format!("Picture ({mime})") };
            vec![Entry::binary("FLAC", label, block.body.len()).with_category(Category::Embedded)]
        }
        APPLICATION => vec![Entry::binary("FLAC", "Application block", block.body.len()).with_category(Category::Embedded)],
        CUESHEET => vec![Entry::binary("FLAC", "Cue sheet", block.body.len()).with_category(Category::Embedded)],
        PADDING => Vec::new(),
        _ => vec![Entry::binary("FLAC", format!("Unknown metadata block {}", block.kind), block.body.len())],
    }
}

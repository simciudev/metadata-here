//! GIF block walker: metadata lives in comment and application extensions.

use std::io::Write;

use metadata_here_core::{Entry, Error, FileFormat, FormatHandler, Input, Result, SanitizeOptions, Sanitized};

use crate::bytes::slice;
use crate::xmp;

const EXTENSION: u8 = 0x21;
const IMAGE: u8 = 0x2C;
const TRAILER: u8 = 0x3B;
const COMMENT_LABEL: u8 = 0xFE;
const APPLICATION_LABEL: u8 = 0xFF;
const LOOPING: [&[u8]; 2] = [b"NETSCAPE2.0", b"ANIMEXTS1.0"];
const XMP_APPLICATION: &[u8] = b"XMP DataXMP";

/// Handles GIF, keeping image data and looping extensions only.
pub struct GifHandler;

enum Block<'a> {
    Extension { label: u8, data: &'a [u8] },
    Image(&'a [u8]),
}

struct Parsed<'a> {
    signature: &'a [u8],
    descriptor: &'a [u8],
    color_table: &'a [u8],
    blocks: Vec<Block<'a>>,
    trailing: usize,
}

impl FormatHandler for GifHandler {
    fn name(&self) -> &'static str {
        "gif"
    }

    fn formats(&self) -> &'static [FileFormat] {
        &[FileFormat::Gif]
    }

    fn inspect(&self, input: &Input<'_>) -> Result<Vec<Entry>> {
        let parsed = parse(input.bytes)?;
        let mut entries = Vec::new();
        for block in &parsed.blocks {
            let Block::Extension { label, data } = block else { continue };
            if *label == COMMENT_LABEL {
                entries.push(Entry::new("GIF", "Comment", text(data)));
            } else if *label == APPLICATION_LABEL
                && let Some((identifier, rest)) = application(data)
                && identifier == XMP_APPLICATION
            {
                entries.extend(xmp::entries(packet(&payload(rest))));
            }
        }
        if parsed.trailing > 0 {
            entries.push(Entry::binary("GIF", "TrailingData", parsed.trailing));
        }
        Ok(entries)
    }

    fn sanitize(&self, input: &Input<'_>, out: &mut dyn Write, _: &SanitizeOptions) -> Result<Sanitized> {
        let parsed = parse(input.bytes)?;
        out.write_all(parsed.signature)?;
        out.write_all(parsed.descriptor)?;
        out.write_all(parsed.color_table)?;
        for block in &parsed.blocks {
            match block {
                Block::Image(bytes) => out.write_all(bytes)?,
                Block::Extension { label, data } => {
                    let keep = *label != COMMENT_LABEL
                        && (*label != APPLICATION_LABEL || application(data).is_some_and(|(identifier, _)| LOOPING.contains(&identifier)));
                    if keep {
                        out.write_all(&[EXTENSION, *label])?;
                        out.write_all(data)?;
                    }
                }
            }
        }
        out.write_all(&[TRAILER])?;
        let notes = match parsed.trailing {
            0 => Vec::new(),
            trailing => vec![format!("Removed {trailing} bytes stored after the end of the GIF stream.")],
        };
        Ok(Sanitized { notes, ..Default::default() })
    }
}

fn malformed(reason: impl std::fmt::Display) -> Error {
    Error::malformed(FileFormat::Gif, reason)
}

fn parse(bytes: &[u8]) -> Result<Parsed<'_>> {
    let Some(signature) = bytes.get(..6).filter(|header| matches!(*header, b"GIF87a" | b"GIF89a")) else {
        return Err(malformed("missing GIF signature"));
    };
    let descriptor = slice(bytes, 6, 7).ok_or_else(|| malformed("truncated screen descriptor"))?;
    let table_size = if descriptor[4] & 0x80 != 0 { 3 << (descriptor[4] & 0x07) << 1 } else { 0 };
    let color_table = slice(bytes, 13, table_size).ok_or_else(|| malformed("truncated color table"))?;
    let mut position = 13 + table_size;

    let mut blocks = Vec::new();
    loop {
        match *bytes.get(position).ok_or_else(|| malformed("the file ends before the trailer"))? {
            EXTENSION => {
                let label = *bytes.get(position + 1).ok_or_else(|| malformed("truncated extension"))?;
                let (data, next) = sub_blocks(bytes, position + 2)?;
                blocks.push(Block::Extension { label, data });
                position = next;
            }
            IMAGE => {
                let (data, next) = image(bytes, position)?;
                blocks.push(Block::Image(data));
                position = next;
            }
            TRAILER => return Ok(Parsed { signature, descriptor, color_table, blocks, trailing: bytes.len() - position - 1 }),
            other => return Err(malformed(format!("unexpected block 0x{other:02X} at offset {position}"))),
        }
    }
}

/// Reads a run of data sub-blocks, returning them with their terminators.
fn sub_blocks(bytes: &[u8], mut position: usize) -> Result<(&[u8], usize)> {
    let start = position;
    loop {
        let length = usize::from(*bytes.get(position).ok_or_else(|| malformed("truncated sub-block"))?);
        position += 1;
        if length == 0 {
            return Ok((&bytes[start..position], position));
        }
        position = position.checked_add(length).ok_or_else(|| malformed("truncated sub-block"))?;
        if position > bytes.len() {
            return Err(malformed("truncated sub-block"));
        }
    }
}

fn image(bytes: &[u8], position: usize) -> Result<(&[u8], usize)> {
    let descriptor = slice(bytes, position, 10).ok_or_else(|| malformed("truncated image descriptor"))?;
    let table_size = if descriptor[9] & 0x80 != 0 { 3 << (descriptor[9] & 0x07) << 1 } else { 0 };
    slice(bytes, position + 10, table_size).ok_or_else(|| malformed("truncated color table"))?;
    slice(bytes, position + 10 + table_size, 1).ok_or_else(|| malformed("truncated image data"))?;
    let (_, next) = sub_blocks(bytes, position + 11 + table_size)?;
    Ok((&bytes[position..next], next))
}

/// The application identifier and the sub-blocks that follow it.
fn application(data: &[u8]) -> Option<(&[u8], &[u8])> {
    let length = usize::from(*data.first()?);
    Some((data.get(1..1 + length)?, data.get(1 + length..)?))
}

/// The data of a run of sub-blocks, with the length bytes removed.
fn payload(data: &[u8]) -> Vec<u8> {
    let mut value = Vec::with_capacity(data.len());
    let mut position = 0;
    while let Some(&length) = data.get(position) {
        let length = usize::from(length);
        position += 1;
        if length == 0 {
            break;
        }
        value.extend_from_slice(data.get(position..position + length).unwrap_or_default());
        position += length;
    }
    value
}

/// The text of a comment extension.
fn text(data: &[u8]) -> String {
    String::from_utf8_lossy(&payload(data)).into_owned()
}

/// The XMP packet inside an application extension, without its magic trailer.
fn packet(data: &[u8]) -> &[u8] {
    const END: &[u8] = b"</x:xmpmeta>";
    let end = memchr::memmem::rfind(data, END)
        .map(|at| at + END.len())
        .unwrap_or_else(|| memchr::memmem::rfind(data, b"<?xpacket end").map(|at| at + b"<?xpacket end".len()).unwrap_or(data.len()));
    &data[..end.min(data.len())]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures;
    use metadata_here_core::Category;

    fn entries(bytes: &[u8]) -> Vec<Entry> {
        fixtures::inspect(&GifHandler, bytes, FileFormat::Gif)
    }

    #[test]
    fn detects_comments_and_xmp() {
        let found = entries(&fixtures::gif_with_metadata());
        let comment = found.iter().find(|entry| entry.key() == "GIF:Comment").unwrap();
        assert_eq!(comment.value, "A holiday comment");
        assert_eq!(comment.category, Category::Description);
        assert_eq!(found.iter().find(|entry| entry.key() == "XMP-xmp:CreatorTool").unwrap().value, "Midjourney");
    }

    #[test]
    fn removes_comments_and_xmp_but_keeps_looping() {
        let original = fixtures::gif_with_metadata();
        let (cleaned, _) = fixtures::clean(&GifHandler, &original, FileFormat::Gif, &SanitizeOptions::default());
        assert!(entries(&cleaned).is_empty());
        assert!(memchr::memmem::find(&cleaned, b"NETSCAPE2.0").is_some());
        assert!(memchr::memmem::find(&cleaned, b"Midjourney").is_none());
        assert_eq!(*cleaned.last().unwrap(), TRAILER);
        fixtures::assert_same_pixels(&original, &cleaned);
    }

    #[test]
    fn saved_gif_is_unchanged_apart_from_dropped_blocks() {
        let base = fixtures::base_gif();
        let (cleaned, _) = fixtures::clean(&GifHandler, &base, FileFormat::Gif, &SanitizeOptions::default());
        assert_eq!(cleaned, base);
        assert!(entries(&cleaned).is_empty());
    }

    #[test]
    fn trailing_bytes_are_reported_and_removed() {
        let mut original = fixtures::base_gif();
        original.extend_from_slice(b"vendor trailer");
        assert_eq!(entries(&original).last().unwrap().key(), "GIF:TrailingData");
        let (cleaned, sanitized) = fixtures::clean(&GifHandler, &original, FileFormat::Gif, &SanitizeOptions::default());
        assert!(memchr::memmem::find(&cleaned, b"vendor trailer").is_none());
        assert!(sanitized.notes.iter().any(|note| note.contains("after the end of the GIF stream")));
        fixtures::assert_same_pixels(&original, &cleaned);
    }

    #[test]
    fn malformed_input_is_reported_not_panicked() {
        for bytes in [b"GIF89a".to_vec(), b"GIF89a\x01\x00\x01\x00\x00\x00\x00".to_vec(), b"nonsense".to_vec()] {
            let tools = metadata_here_core::ExternalTools::none();
            let input = Input { bytes: &bytes, path: std::path::Path::new("broken.gif"), format: FileFormat::Gif, tools: &tools };
            assert!(matches!(GifHandler.inspect(&input), Err(Error::Malformed { .. })), "{bytes:?}");
        }
    }
}

//! WebP RIFF chunks: metadata lives in EXIF, XMP and ICCP chunks.

use std::borrow::Cow;
use std::io::Write;

use metadata_here_core::{Entry, Error, FileFormat, FormatHandler, Input, Result, SanitizeOptions, Sanitized};

use crate::bytes::{le_u32, slice};
use crate::{exif, icc, xmp};

const KEPT: [&[u8; 4]; 7] = [b"VP8 ", b"VP8L", b"VP8X", b"ALPH", b"ANIM", b"ANMF", b"ICCP"];
const ICC_FLAG: u8 = 0x20;
const EXIF_FLAG: u8 = 0x08;
const XMP_FLAG: u8 = 0x04;

/// Handles WebP, keeping only image, animation and kept color-profile chunks.
pub struct WebpHandler;

struct Chunk<'a> {
    kind: [u8; 4],
    data: &'a [u8],
}

struct Parsed<'a> {
    chunks: Vec<Chunk<'a>>,
    end: usize,
}

impl FormatHandler for WebpHandler {
    fn name(&self) -> &'static str {
        "webp"
    }

    fn formats(&self) -> &'static [FileFormat] {
        &[FileFormat::Webp]
    }

    fn inspect(&self, input: &Input<'_>) -> Result<Vec<Entry>> {
        let parsed = parse(input.bytes)?;
        let mut entries: Vec<Entry> = parsed.chunks.iter().flat_map(entries).collect();
        if let Some(trailing) = input.bytes.len().checked_sub(parsed.end).filter(|trailing| *trailing > 0) {
            entries.push(Entry::binary("WebP", "TrailingData", trailing));
        }
        Ok(entries)
    }

    fn sanitize(&self, input: &Input<'_>, out: &mut dyn Write, options: &SanitizeOptions) -> Result<Sanitized> {
        let parsed = parse(input.bytes)?;
        let orientation = parsed
            .chunks
            .iter()
            .find_map(|chunk| (chunk.kind == *b"EXIF").then(|| orientation(chunk.data)).flatten())
            .filter(|&value| options.keep_orientation && value != 1);
        let mut kept: Vec<([u8; 4], Cow<'_, [u8]>)> = Vec::with_capacity(parsed.chunks.len());
        let mut removed_flags = 0u8;
        for chunk in &parsed.chunks {
            if KEPT.contains(&&chunk.kind) && (chunk.kind != *b"ICCP" || options.keep_color_profile) {
                kept.push((chunk.kind, Cow::Borrowed(chunk.data)));
            } else if chunk.kind == *b"EXIF" {
                removed_flags |= EXIF_FLAG;
                if let Some(value) = orientation {
                    kept.push((chunk.kind, Cow::Owned(exif::orientation_block(value))));
                    removed_flags &= !EXIF_FLAG;
                }
            } else if chunk.kind == *b"ICCP" {
                removed_flags |= ICC_FLAG;
            } else if chunk.kind == *b"XMP " {
                removed_flags |= XMP_FLAG;
            }
        }
        out.write_all(b"RIFF")?;
        out.write_all(&riff_size(&kept).to_le_bytes())?;
        out.write_all(b"WEBP")?;
        for (kind, data) in &kept {
            let data = if *kind == *b"VP8X" { flagged(data, removed_flags) } else { data.to_vec() };
            let length = u32::try_from(data.len()).map_err(|_| malformed("chunk is too large"))?;
            out.write_all(kind)?;
            out.write_all(&length.to_le_bytes())?;
            out.write_all(&data)?;
            if data.len() % 2 == 1 {
                out.write_all(&[0])?;
            }
        }
        let mut notes = Vec::new();
        if let Some(trailing) = input.bytes.len().checked_sub(parsed.end).filter(|trailing| *trailing > 0) {
            notes.push(format!("Removed {trailing} bytes stored after the last WebP chunk."));
        }
        Ok(Sanitized { notes, ..Default::default() })
    }
}

fn malformed(reason: impl std::fmt::Display) -> Error {
    Error::malformed(FileFormat::Webp, reason)
}

fn parse(bytes: &[u8]) -> Result<Parsed<'_>> {
    if bytes.get(..4) != Some(b"RIFF") || bytes.get(8..12) != Some(b"WEBP") {
        return Err(malformed("missing RIFF/WEBP header"));
    }
    let mut found = Vec::new();
    let mut position = 12;
    while position + 8 <= bytes.len() {
        let (Some(kind), Some(length)) = (slice(bytes, position, 4).and_then(|kind| kind.try_into().ok()), le_u32(bytes, position + 4))
        else {
            break;
        };
        let Some(data) = slice(bytes, position + 8, length as usize) else { break };
        found.push(Chunk { kind, data });
        position += 8 + length as usize + (length as usize & 1);
    }
    if found.is_empty() {
        return Err(malformed("no image chunks"));
    }
    Ok(Parsed { chunks: found, end: position.min(bytes.len()) })
}

fn entries(chunk: &Chunk<'_>) -> Vec<Entry> {
    match &chunk.kind {
        b"EXIF" => exif::entries(chunk.data.strip_prefix(b"Exif\0\0").unwrap_or(chunk.data)),
        b"XMP " => xmp::entries(chunk.data),
        b"ICCP" => vec![icc::entry(chunk.data)],
        kind if KEPT.contains(&kind) => Vec::new(),
        kind => vec![Entry::binary("WebP", String::from_utf8_lossy(kind).trim().to_string(), chunk.data.len())],
    }
}

/// The VP8X feature flags with the dropped chunks' bits cleared.
fn flagged(data: &[u8], removed: u8) -> Vec<u8> {
    let mut flags = data.to_vec();
    if let Some(first) = flags.first_mut() {
        *first &= !removed;
    }
    flags
}

fn orientation(data: &[u8]) -> Option<u16> {
    exif::orientation(data.strip_prefix(b"Exif\0\0").unwrap_or(data))
}

fn riff_size(kept: &[([u8; 4], Cow<'_, [u8]>)]) -> u32 {
    let payload: usize = kept.iter().map(|(_, data)| 8 + data.len() + (data.len() & 1)).sum();
    (payload + 4) as u32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::{self, keys};
    use metadata_here_core::Category;

    fn entries(bytes: &[u8]) -> Vec<Entry> {
        fixtures::inspect(&WebpHandler, bytes, FileFormat::Webp)
    }

    fn flags(bytes: &[u8]) -> u8 {
        parse(bytes)
            .map(|parsed| parsed.chunks)
            .expect("valid webp")
            .iter()
            .find(|chunk| chunk.kind == *b"VP8X")
            .and_then(|chunk| chunk.data.first().copied())
            .unwrap_or_default()
    }

    #[test]
    fn detects_exif_xmp_profile_and_vendor_chunks() {
        let found = entries(&fixtures::webp_with_metadata(1));
        for (key, category) in [
            ("EXIF:Make", Category::Device),
            ("XMP-xmp:CreatorTool", Category::Software),
            ("ICC:ProfileDescription", Category::ColorProfile),
            ("WebP:ZzZz", Category::Other),
        ] {
            let entry = found.iter().find(|entry| entry.key() == key).unwrap_or_else(|| panic!("missing {key} in {:?}", keys(&found)));
            assert_eq!(entry.category, category, "{key}");
        }
        assert_eq!(found.iter().find(|entry| entry.key() == "ICC:ProfileDescription").unwrap().value, "sRGB IEC61966-2.1");
    }

    #[test]
    fn removes_metadata_and_clears_the_vp8x_flags() {
        let original = fixtures::webp_with_metadata(1);
        assert_eq!(flags(&original), 0x2C);
        let (cleaned, _) = fixtures::clean(&WebpHandler, &original, FileFormat::Webp, &SanitizeOptions::default());
        assert!(entries(&cleaned).is_empty());
        assert_eq!(flags(&cleaned), 0x00);
        assert_eq!(&cleaned[..4], b"RIFF");
        assert_eq!(&cleaned[4..8], &((cleaned.len() - 8) as u32).to_le_bytes());
        fixtures::assert_same_pixels(&original, &cleaned);
    }

    #[test]
    fn color_profile_is_kept_when_asked() {
        let options = SanitizeOptions { keep_color_profile: true, keep_orientation: false };
        let (cleaned, _) = fixtures::clean(&WebpHandler, &fixtures::webp_with_metadata(1), FileFormat::Webp, &options);
        assert_eq!(keys(&entries(&cleaned)), ["ICC:ProfileDescription"]);
        assert_eq!(flags(&cleaned), 0x20);
    }

    #[test]
    fn orientation_is_kept_as_a_minimal_exif_chunk() {
        let original = fixtures::webp_with_metadata(6);
        let (cleaned, _) = fixtures::clean(&WebpHandler, &original, FileFormat::Webp, &SanitizeOptions::default());
        assert_eq!(keys(&entries(&cleaned)), ["EXIF:Orientation"]);
        assert_eq!(flags(&cleaned), 0x08);
        fixtures::assert_same_pixels(&original, &cleaned);
    }

    #[test]
    fn trailing_bytes_are_reported_and_removed() {
        let mut original = fixtures::base_webp();
        original.extend_from_slice(b"vendor trailer");
        assert_eq!(entries(&original).last().unwrap().key(), "WebP:TrailingData");
        let (cleaned, sanitized) = fixtures::clean(&WebpHandler, &original, FileFormat::Webp, &SanitizeOptions::default());
        assert!(memchr::memmem::find(&cleaned, b"vendor trailer").is_none());
        assert!(sanitized.notes.iter().any(|note| note.contains("after the last WebP chunk")));
        fixtures::assert_same_pixels(&original, &cleaned);
    }

    #[test]
    fn malformed_input_is_reported_not_panicked() {
        for bytes in [b"RIFF".to_vec(), b"RIFF\x10\0\0\0WEBPVP8 ".to_vec(), b"nonsense".to_vec()] {
            let tools = metadata_here_core::ExternalTools::none();
            let input = Input { bytes: &bytes, path: std::path::Path::new("broken.webp"), format: FileFormat::Webp, tools: &tools };
            assert!(matches!(WebpHandler.inspect(&input), Err(Error::Malformed { .. })), "{bytes:?}");
        }
    }
}

//! PNG chunk walker: metadata lives in ancillary text, EXIF, time and ICC chunks.

use std::io::Write;

use metadata_here_core::{Entry, Error, FileFormat, FormatHandler, Input, Result, SanitizeOptions, Sanitized};

use crate::bytes::{be_u16, be_u32, latin1, slice};
use crate::{c2pa, exif, icc, xmp};

const SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
const XMP_KEYWORD: &str = "XML:com.adobe.xmp";
const KEPT: [&[u8; 4]; 20] = [
    b"IHDR", b"PLTE", b"IDAT", b"IEND", b"tRNS", b"gAMA", b"cHRM", b"sRGB", b"sBIT", b"bKGD", b"pHYs", b"acTL", b"fcTL", b"fdAT", b"cICP",
    b"mDCv", b"cLLi", b"sPLT", b"hIST", b"oFFs",
];

/// Handles PNG and APNG, keeping every chunk that affects rendering.
pub struct PngHandler;

struct Chunk<'a> {
    kind: [u8; 4],
    data: &'a [u8],
}

struct Parsed<'a> {
    chunks: Vec<Chunk<'a>>,
    /// Offset just past the IEND chunk.
    end: usize,
}

impl FormatHandler for PngHandler {
    fn name(&self) -> &'static str {
        "png"
    }

    fn formats(&self) -> &'static [FileFormat] {
        &[FileFormat::Png]
    }

    fn inspect(&self, input: &Input<'_>) -> Result<Vec<Entry>> {
        let parsed = parse(input.bytes)?;
        let mut entries: Vec<Entry> = parsed.chunks.iter().flat_map(entries).collect();
        if let Some(trailing) = input.bytes.len().checked_sub(parsed.end).filter(|trailing| *trailing > 0) {
            entries.push(Entry::binary("PNG", "TrailingData", trailing));
        }
        Ok(entries)
    }

    fn sanitize(&self, input: &Input<'_>, out: &mut dyn Write, options: &SanitizeOptions) -> Result<Sanitized> {
        let parsed = parse(input.bytes)?;
        let orientation = parsed.chunks.iter().find_map(|chunk| (chunk.kind == *b"eXIf").then(|| orientation(chunk.data)).flatten());
        let orientation = orientation.filter(|&value| options.keep_orientation && value != 1);

        out.write_all(SIGNATURE)?;
        let mut notes = Vec::new();
        let mut unknown: Vec<String> = Vec::new();
        for chunk in &parsed.chunks {
            let kind = String::from_utf8_lossy(&chunk.kind).into_owned();
            if kept(&chunk.kind) || (options.keep_color_profile && chunk.kind == *b"iCCP") {
                write_chunk(out, &chunk.kind, chunk.data)?;
                if chunk.kind == *b"IHDR"
                    && let Some(value) = orientation
                {
                    write_chunk(out, b"eXIf", &exif::orientation_block(value))?;
                }
            } else if !chunk.kind[0].is_ascii_uppercase() {
                continue;
            } else if !DROPPED.contains(&kind.as_str()) {
                write_chunk(out, &chunk.kind, chunk.data)?;
                if !unknown.contains(&kind) {
                    unknown.push(kind);
                }
            }
        }
        if !unknown.is_empty() {
            notes.push(format!("Kept unknown critical PNG chunks that may carry metadata: {}.", unknown.join(", ")));
        }
        if let Some(trailing) = input.bytes.len().checked_sub(parsed.end).filter(|trailing| *trailing > 0) {
            notes.push(format!("Removed {trailing} bytes stored after the end of the PNG stream."));
        }
        Ok(Sanitized { notes, ..Default::default() })
    }
}

const DROPPED: [&str; 7] = ["tEXt", "zTXt", "iTXt", "eXIf", "tIME", "iCCP", "caBX"];

fn malformed(reason: impl std::fmt::Display) -> Error {
    Error::malformed(FileFormat::Png, reason)
}

fn parse(bytes: &[u8]) -> Result<Parsed<'_>> {
    if bytes.get(..8) != Some(SIGNATURE.as_slice()) {
        return Err(malformed("missing PNG signature"));
    }
    let mut found = Vec::new();
    let mut position = 8;
    loop {
        let length = be_u32(bytes, position).ok_or_else(|| malformed("truncated chunk header"))? as usize;
        let kind: [u8; 4] = slice(bytes, position + 4, 4)
            .ok_or_else(|| malformed("truncated chunk header"))?
            .try_into()
            .map_err(|_| malformed("truncated chunk header"))?;
        let data = slice(bytes, position + 8, length).ok_or_else(|| malformed("truncated chunk"))?;
        found.push(Chunk { kind, data });
        position += 12 + length;
        if kind == *b"IEND" {
            return Ok(Parsed { chunks: found, end: position });
        }
        if position >= bytes.len() {
            return Err(malformed("the file ends before the IEND chunk"));
        }
    }
}

fn entries(chunk: &Chunk<'_>) -> Vec<Entry> {
    match &chunk.kind {
        b"tEXt" => keyword_text(chunk.data).map(|(keyword, text)| vec![Entry::new("PNG-text", keyword, latin1(text))]).unwrap_or_default(),
        b"zTXt" => ztxt(chunk.data),
        b"iTXt" => itxt(chunk.data),
        b"eXIf" => {
            let tiff = chunk.data.strip_prefix(b"Exif\0\0").unwrap_or(chunk.data);
            exif::entries(tiff)
        }
        b"tIME" => time(chunk.data).map(|value| vec![Entry::new("PNG", "ModifyDate", value)]).unwrap_or_default(),
        b"iCCP" => vec![icc::entry(&inflate(chunk.data.get(2..).unwrap_or_default()).unwrap_or_else(|| chunk.data.to_vec()))],
        b"caBX" => c2pa::entries(chunk.data),
        _ => Vec::new(),
    }
}

fn keyword_text(data: &[u8]) -> Option<(String, &[u8])> {
    let end = memchr::memchr(0, data)?;
    Some((String::from_utf8_lossy(&data[..end]).into_owned(), &data[end + 1..]))
}

fn ztxt(data: &[u8]) -> Vec<Entry> {
    let Some((keyword, rest)) = keyword_text(data) else { return Vec::new() };
    let text = inflate(rest.get(1..).unwrap_or_default());
    vec![text_entry(keyword, text)]
}

fn itxt(data: &[u8]) -> Vec<Entry> {
    let Some((keyword, rest)) = keyword_text(data) else { return Vec::new() };
    let Some((&compressed, rest)) = rest.split_first() else { return Vec::new() };
    let rest = rest.get(1..).unwrap_or_default();
    let Some((_, rest)) = keyword_text(rest) else { return Vec::new() };
    let Some((_, text)) = keyword_text(rest) else { return Vec::new() };
    let text = match compressed {
        0 => latin1(text),
        _ => String::from_utf8_lossy(&inflate(text).unwrap_or_default()).into_owned(),
    };
    if keyword == XMP_KEYWORD { xmp::entries(text.as_bytes()) } else { vec![Entry::new("PNG-text", keyword, text)] }
}

fn text_entry(keyword: String, text: Option<Vec<u8>>) -> Entry {
    match text {
        Some(text) => Entry::new("PNG-text", keyword, String::from_utf8_lossy(&text)),
        None => Entry::new("PNG-text", keyword, "compressed text"),
    }
}

fn inflate(data: &[u8]) -> Option<Vec<u8>> {
    miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(data, 16 * 1024 * 1024).ok()
}

fn time(data: &[u8]) -> Option<String> {
    let year = be_u16(data, 0)?;
    let parts = data.get(2..7)?;
    Some(format!("{year:04}-{:02}-{:02} {:02}:{:02}:{:02}", parts[0], parts[1], parts[2], parts[3], parts[4]))
}

fn orientation(tiff: &[u8]) -> Option<u16> {
    let tiff = tiff.strip_prefix(b"Exif\0\0").unwrap_or(tiff);
    exif::orientation(tiff)
}

fn kept(kind: &[u8; 4]) -> bool {
    KEPT.contains(&kind)
}

fn write_chunk(out: &mut dyn Write, kind: &[u8; 4], data: &[u8]) -> Result<()> {
    let length = u32::try_from(data.len()).map_err(|_| malformed("chunk is too large"))?;
    let mut crc = crc32fast::Hasher::new();
    crc.update(kind);
    crc.update(data);
    out.write_all(&length.to_be_bytes())?;
    out.write_all(kind)?;
    out.write_all(data)?;
    out.write_all(&crc.finalize().to_be_bytes())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::{self, keys};

    fn entries(bytes: &[u8]) -> Vec<Entry> {
        fixtures::inspect(&PngHandler, bytes, FileFormat::Png)
    }

    #[test]
    fn detects_every_metadata_chunk() {
        let found = entries(&fixtures::png_with_metadata(false));
        for key in [
            "PNG-text:Author",
            "PNG-text:parameters",
            "XMP-xmp:CreatorTool",
            "EXIF:Make",
            "PNG:ModifyDate",
            "ICC:ProfileDescription",
            "C2PA:ManifestStore",
        ] {
            assert!(found.iter().any(|entry| entry.key() == key), "missing {key} in {:?}", keys(&found));
        }
        assert_eq!(found.iter().find(|entry| entry.key() == "PNG:ModifyDate").unwrap().value, "2024-05-04 12:34:56");
        assert_eq!(found.iter().find(|entry| entry.key() == "PNG-text:Author").unwrap().value, "Ada Lovelace");
    }

    #[test]
    fn reads_compressed_text_and_xmp() {
        let found = entries(&fixtures::png_with_metadata(true));
        assert_eq!(found.iter().find(|entry| entry.key() == "PNG-text:Comment").unwrap().value, "A compressed comment");
        assert!(found.iter().any(|entry| entry.key() == "XMP-xmp:CreatorTool"));
    }

    #[test]
    fn removes_every_metadata_chunk() {
        let options = SanitizeOptions { keep_color_profile: false, keep_orientation: false };
        for compressed in [false, true] {
            let original = fixtures::png_with_metadata(compressed);
            let (cleaned, _) = fixtures::clean(&PngHandler, &original, FileFormat::Png, &options);
            assert!(entries(&cleaned).is_empty());
            assert!(memchr::memmem::find(&cleaned, b"unknown ancillary").is_none());
            fixtures::assert_same_pixels(&original, &cleaned);
        }
    }

    #[test]
    fn orientation_and_color_profile_are_rewritten_or_kept() {
        let original = fixtures::png_with_metadata(false);
        let (cleaned, _) = fixtures::clean(&PngHandler, &original, FileFormat::Png, &SanitizeOptions::default());
        assert_eq!(keys(&entries(&cleaned)), ["EXIF:Orientation"]);

        let options = SanitizeOptions { keep_color_profile: true, keep_orientation: false };
        let (cleaned, _) = fixtures::clean(&PngHandler, &original, FileFormat::Png, &options);
        assert_eq!(keys(&entries(&cleaned)), ["ICC:ProfileDescription"]);
        fixtures::assert_same_pixels(&original, &cleaned);
    }

    #[test]
    fn trailing_bytes_are_reported_and_removed() {
        let mut original = fixtures::base_png();
        original.extend_from_slice(b"vendor trailer");
        let found = entries(&original);
        assert_eq!(found.last().unwrap().key(), "PNG:TrailingData");
        let (cleaned, sanitized) = fixtures::clean(&PngHandler, &original, FileFormat::Png, &SanitizeOptions::default());
        assert!(memchr::memmem::find(&cleaned, b"vendor trailer").is_none());
        assert!(sanitized.notes.iter().any(|note| note.contains("after the end of the PNG stream")));
        fixtures::assert_same_pixels(&original, &cleaned);
    }

    #[test]
    fn malformed_input_is_reported_not_panicked() {
        for bytes in [b"\x89PNG\r\n\x1a\n".to_vec(), b"\x89PNG\r\n\x1a\n\0\0\0\x0diHDR".to_vec(), b"not a png".to_vec()] {
            let tools = metadata_here_core::ExternalTools::none();
            let input = Input { bytes: &bytes, path: std::path::Path::new("broken.png"), format: FileFormat::Png, tools: &tools };
            assert!(matches!(PngHandler.inspect(&input), Err(Error::Malformed { .. })), "{bytes:?}");
        }
    }
}

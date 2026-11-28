//! JPEG segment walker: metadata lives in APPn and COM segments.

use std::borrow::Cow;
use std::io::Write;
use std::ops::Range;

use memchr::memchr;
use metadata_here_core::{Entry, Error, FileFormat, FormatHandler, Input, Result, SanitizeOptions, Sanitized};

use crate::bytes::{be_u16, c_string, le_u32, slice};
use crate::{c2pa, exif, icc, iptc, xmp};

const SOI: u8 = 0xD8;
const EOI: u8 = 0xD9;
const SOS: u8 = 0xDA;
const COM: u8 = 0xFE;
const APP0: u8 = 0xE0;
const APP1: u8 = 0xE1;
const APP2: u8 = 0xE2;
const APP11: u8 = 0xEB;
const APP13: u8 = 0xED;
const APP14: u8 = 0xEE;

const EXIF_SIGNATURE: &[u8] = b"Exif\0\0";
const XMP_SIGNATURE: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";
const EXTENDED_XMP_SIGNATURE: &[u8] = b"http://ns.adobe.com/xmp/extension/\0";
const ICC_SIGNATURE: &[u8] = b"ICC_PROFILE\0";
const PHOTOSHOP_SIGNATURE: &[u8] = b"Photoshop 3.0\0";
const JFIF_SIGNATURE: &[u8] = b"JFIF\0";
const JFXX_SIGNATURE: &[u8] = b"JFXX\0";
const EXTENDED_XMP_HEADER: usize = 32 + 4 + 4;

/// Handles JPEG, keeping only the image itself, its tables and JFIF/Adobe headers.
pub struct JpegHandler;

enum Piece<'a> {
    Segment { marker: u8, payload: &'a [u8] },
    Entropy(Range<usize>),
}

struct Parsed<'a> {
    pieces: Vec<Piece<'a>>,
    end: usize,
    trailing: usize,
}

impl FormatHandler for JpegHandler {
    fn name(&self) -> &'static str {
        "jpeg"
    }

    fn formats(&self) -> &'static [FileFormat] {
        &[FileFormat::Jpeg]
    }

    fn inspect(&self, input: &Input<'_>) -> Result<Vec<Entry>> {
        let parsed = parse(input.bytes)?;
        let mut entries = Vec::new();
        let mut extended_xmp: Vec<(Vec<u8>, usize, usize, &[u8])> = Vec::new();
        let mut icc_parts: Vec<(usize, &[u8])> = Vec::new();
        let mut jumbf: Vec<&[u8]> = Vec::new();

        for piece in &parsed.pieces {
            let Piece::Segment { marker, payload } = piece else { continue };
            match *marker {
                APP0 => entries.extend(app0_entries(payload)),
                APP1 if payload.starts_with(EXIF_SIGNATURE) => entries.extend(exif::entries(&payload[EXIF_SIGNATURE.len()..])),
                APP1 if payload.starts_with(XMP_SIGNATURE) => entries.extend(xmp::entries(&payload[XMP_SIGNATURE.len()..])),
                APP1 if payload.starts_with(EXTENDED_XMP_SIGNATURE) => {
                    let rest = &payload[EXTENDED_XMP_SIGNATURE.len()..];
                    if let (Some(guid), Some(total), Some(offset), Some(data)) =
                        (rest.get(..32), le_u32(rest, 32), le_u32(rest, 36), rest.get(EXTENDED_XMP_HEADER..))
                    {
                        extended_xmp.push((guid.to_vec(), total as usize, offset as usize, data));
                    }
                }
                APP2 if payload.starts_with(ICC_SIGNATURE) => {
                    if let Some(sequence) = payload.get(12) {
                        icc_parts.push((usize::from(*sequence), payload.get(14..).unwrap_or_default()));
                    }
                }
                APP11 if payload.starts_with(b"JP") => jumbf.push(payload.get(4..).unwrap_or_default()),
                APP13 if payload.starts_with(PHOTOSHOP_SIGNATURE) => {
                    entries.extend(iptc::photoshop_entries(&payload[PHOTOSHOP_SIGNATURE.len()..]));
                }
                COM => entries.push(Entry::new("JPEG", "Comment", c_string(payload))),
                _ => {}
            }
        }

        icc_parts.sort_by_key(|(sequence, _)| *sequence);
        let profile: Vec<u8> = icc_parts.iter().flat_map(|(_, part)| *part).copied().collect();
        if !profile.is_empty() {
            entries.push(icc::entry(&profile));
        }
        entries.extend(assembled_xmp(&extended_xmp));
        if !jumbf.is_empty() {
            let store: Vec<u8> = jumbf.iter().flat_map(|part| *part).copied().collect();
            entries.extend(c2pa::entries(&store));
        }
        if parsed.trailing > 0 {
            entries.push(Entry::binary("JPEG", "TrailingData", parsed.trailing));
        }
        Ok(entries)
    }

    fn sanitize(&self, input: &Input<'_>, out: &mut dyn Write, options: &SanitizeOptions) -> Result<Sanitized> {
        let parsed = parse(input.bytes)?;
        let orientation = orientation_of(&parsed).filter(|_| options.keep_orientation).filter(|&value| value != 1);
        let mut orientation = orientation;
        let mut notes = Vec::new();

        out.write_all(&[0xFF, SOI])?;
        for piece in &parsed.pieces {
            match piece {
                Piece::Entropy(range) => out.write_all(&input.bytes[range.clone()])?,
                Piece::Segment { marker, payload } => match *marker {
                    APP0 if payload.starts_with(JFIF_SIGNATURE) => write_segment(out, APP0, &minimum_jfif(payload))?,
                    APP1 if payload.starts_with(EXIF_SIGNATURE) => {
                        if let Some(value) = orientation.take() {
                            let mut block = EXIF_SIGNATURE.to_vec();
                            block.extend_from_slice(&exif::orientation_block(value));
                            write_segment(out, APP1, &block)?;
                        }
                    }
                    APP2 if options.keep_color_profile && payload.starts_with(ICC_SIGNATURE) => write_segment(out, APP2, payload)?,
                    APP14 => write_segment(out, APP14, payload)?,
                    0xC0..=0xDF => write_segment(out, *marker, payload)?,
                    _ => {}
                },
            }
        }
        out.write_all(&[0xFF, EOI])?;
        if parsed.end < input.bytes.len() {
            notes.push(format!(
                "Removed {} bytes stored after the end of the image, such as MPF secondary images or vendor trailers.",
                input.bytes.len() - parsed.end
            ));
        }
        Ok(Sanitized { notes, ..Default::default() })
    }
}

fn malformed(reason: impl std::fmt::Display) -> Error {
    Error::malformed(FileFormat::Jpeg, reason)
}

fn parse(bytes: &[u8]) -> Result<Parsed<'_>> {
    if bytes.get(..2) != Some([0xFF, SOI].as_slice()) {
        return Err(malformed("missing start-of-image marker"));
    }
    let mut pieces = Vec::new();
    let mut position = 2;
    loop {
        if bytes.get(position) != Some(&0xFF) {
            return Err(malformed(format!("expected a marker at offset {position}")));
        }
        while bytes.get(position) == Some(&0xFF) {
            position += 1;
        }
        let marker = *bytes.get(position).ok_or_else(|| malformed("truncated marker"))?;
        position += 1;
        if marker == EOI {
            return Ok(Parsed { pieces, end: position, trailing: bytes.len() - position });
        }
        if marker == SOI || marker == 0x01 || (0xD0..=0xD7).contains(&marker) {
            continue;
        }
        let length = usize::from(be_u16(bytes, position).ok_or_else(|| malformed("truncated segment header"))?);
        let payload =
            length.checked_sub(2).and_then(|length| slice(bytes, position + 2, length)).ok_or_else(|| malformed("truncated segment"))?;
        position += length;
        pieces.push(Piece::Segment { marker, payload });
        if marker == SOS {
            let start = position;
            position = scan(bytes, position)?;
            pieces.push(Piece::Entropy(start..position));
        }
    }
}

/// Skips entropy-coded data, honouring byte stuffing and restart markers.
fn scan(bytes: &[u8], mut position: usize) -> Result<usize> {
    loop {
        let offset = memchr(0xFF, bytes.get(position..).unwrap_or_default())
            .ok_or_else(|| malformed("scan data ends without an end-of-image marker"))?;
        let at = position + offset;
        let next = *bytes.get(at + 1).ok_or_else(|| malformed("truncated scan data"))?;
        match next {
            0x00 | 0xD0..=0xD7 => position = at + 2,
            0xFF => position = at + 1,
            _ => return Ok(at),
        }
    }
}

fn app0_entries(payload: &[u8]) -> Vec<Entry> {
    if payload.starts_with(JFXX_SIGNATURE) {
        return vec![Entry::binary("JFIF", "ThumbnailImage", payload.len().saturating_sub(JFXX_SIGNATURE.len() + 1))];
    }
    if !payload.starts_with(JFIF_SIGNATURE) {
        return Vec::new();
    }
    let thumbnail = payload.get(12).zip(payload.get(13)).map(|(w, h)| 3 * usize::from(*w) * usize::from(*h)).unwrap_or_default();
    if thumbnail == 0 { Vec::new() } else { vec![Entry::binary("JFIF", "ThumbnailImage", thumbnail)] }
}

/// A JFIF header with its embedded thumbnail removed: both dimensions become zero.
fn minimum_jfif(payload: &[u8]) -> Cow<'_, [u8]> {
    match payload.get(..14) {
        Some(header) => {
            let mut header = header.to_vec();
            header[12] = 0;
            header[13] = 0;
            Cow::Owned(header)
        }
        None => Cow::Borrowed(payload),
    }
}

/// Rebuilds serialised extended XMP packets, one per GUID.
fn assembled_xmp(chunks: &[(Vec<u8>, usize, usize, &[u8])]) -> Vec<Entry> {
    let mut packets: Vec<(&[u8], Vec<u8>)> = Vec::new();
    for (guid, total, offset, data) in chunks {
        let index = match packets.iter().position(|(existing, _)| *existing == guid.as_slice()) {
            Some(index) => index,
            None => {
                packets.push((guid, vec![0; (*total).min(16 * 1024 * 1024)]));
                packets.len() - 1
            }
        };
        let buffer = &mut packets[index].1;
        if let Some(target) = buffer.get_mut(*offset..*offset + data.len()) {
            target.copy_from_slice(data);
        }
    }
    packets.into_iter().filter(|(_, packet)| packet.iter().any(|&byte| byte != 0)).flat_map(|(_, packet)| xmp::entries(&packet)).collect()
}

fn orientation_of(parsed: &Parsed<'_>) -> Option<u16> {
    parsed.pieces.iter().find_map(|piece| match piece {
        Piece::Segment { marker: APP1, payload } if payload.starts_with(EXIF_SIGNATURE) => {
            exif::orientation(&payload[EXIF_SIGNATURE.len()..])
        }
        _ => None,
    })
}

fn write_segment(out: &mut dyn Write, marker: u8, payload: &[u8]) -> Result<()> {
    let length = payload.len().checked_add(2).filter(|length| *length <= 0xFFFF).ok_or_else(|| malformed("segment is too large"))?;
    out.write_all(&[0xFF, marker])?;
    out.write_all(&(length as u16).to_be_bytes())?;
    out.write_all(payload)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::{self, keys};
    use metadata_here_core::Category;

    fn entries(bytes: &[u8]) -> Vec<Entry> {
        fixtures::inspect(&JpegHandler, bytes, FileFormat::Jpeg)
    }

    fn clean(bytes: &[u8], options: &SanitizeOptions) -> (Vec<u8>, Sanitized) {
        fixtures::clean(&JpegHandler, bytes, FileFormat::Jpeg, options)
    }

    fn without_orientation() -> SanitizeOptions {
        SanitizeOptions { keep_orientation: false, ..SanitizeOptions::default() }
    }

    /// A file with two scans, byte stuffing and a restart marker but no metadata.
    fn synthetic_scan_jpeg() -> Vec<u8> {
        let mut bytes = vec![0xFF, SOI];
        bytes.extend_from_slice(&fixtures::jpeg_segment(0xDB, &[0; 65]));
        bytes.extend_from_slice(&fixtures::jpeg_segment(0xC0, &[8, 0, 8, 0, 8, 3]));
        bytes.extend_from_slice(&fixtures::jpeg_segment(0xC4, &[0; 20]));
        bytes.extend_from_slice(&fixtures::jpeg_segment(SOS, &[1, 1, 0, 0, 63, 0]));
        bytes.extend_from_slice(&[0x12, 0xFF, 0x00, 0x34, 0xFF, 0xD0, 0x56]);
        bytes.extend_from_slice(&fixtures::jpeg_segment(SOS, &[1, 1, 0, 0, 63, 0]));
        bytes.extend_from_slice(&[0x78, 0xFF, 0x00, 0x9A]);
        bytes.extend_from_slice(&[0xFF, EOI]);
        bytes
    }

    #[test]
    fn detects_every_metadata_kind() {
        let found = entries(&fixtures::jpeg_with_metadata());
        for (key, category) in [
            ("GPS:GPSLatitude", Category::Location),
            ("EXIF:Make", Category::Device),
            ("EXIF:DateTimeOriginal", Category::Time),
            ("XMP-xmp:CreatorTool", Category::Software),
            ("IPTC:By-line", Category::Author),
            ("ICC:ProfileDescription", Category::ColorProfile),
            ("JPEG:Comment", Category::Description),
            ("C2PA:ManifestStore", Category::Ai),
            ("JFIF:ThumbnailImage", Category::Thumbnail),
            ("JPEG:TrailingData", Category::Other),
        ] {
            let entry = found.iter().find(|entry| entry.key() == key).unwrap_or_else(|| panic!("missing {key} in {:?}", keys(&found)));
            assert_eq!(entry.category, category, "{key}");
        }
        let generator = found.iter().find(|entry| entry.key() == "C2PA:ClaimGenerator").unwrap();
        assert!(generator.value.contains("Adobe Firefly"), "{}", generator.value);
    }

    #[test]
    fn removes_everything_but_the_orientation_flag() {
        let original = fixtures::jpeg_with_metadata();
        let (cleaned, sanitized) = clean(&original, &SanitizeOptions::default());
        assert_eq!(keys(&entries(&cleaned)), ["EXIF:Orientation"]);
        assert!(sanitized.notes.iter().any(|note| note.contains("after the end of the image")));
        fixtures::assert_same_pixels(&original, &cleaned);
    }

    #[test]
    fn orientation_is_dropped_when_not_kept() {
        let (cleaned, _) = clean(&fixtures::jpeg_with_metadata(), &without_orientation());
        assert!(entries(&cleaned).is_empty());
    }

    #[test]
    fn color_profile_is_kept_when_asked() {
        let original = fixtures::jpeg_with_metadata();
        let options = SanitizeOptions { keep_color_profile: true, ..SanitizeOptions::default() };
        let (cleaned, _) = clean(&original, &options);
        assert_eq!(keys(&entries(&cleaned)), ["EXIF:Orientation", "ICC:ProfileDescription"]);
        fixtures::assert_same_pixels(&original, &cleaned);
    }

    #[test]
    fn scan_data_survives_byte_for_byte() {
        let original = synthetic_scan_jpeg();
        let (cleaned, _) = clean(&original, &SanitizeOptions::default());
        assert_eq!(cleaned, original);
    }

    #[test]
    fn malformed_input_is_reported_not_panicked() {
        for bytes in [
            b"\xFF\xD8\xFF\xE1\x00".to_vec(),
            b"\xFF\xD8\xFF\xE1\xFF\xFF".to_vec(),
            vec![0xFF, SOI, 0xFF, SOS, 0x00, 0x02],
            vec![0xFF, SOI, 0xFF, 0xE0, 0x00, 0x0A, 0x01],
            b"not a jpeg".to_vec(),
        ] {
            let tools = metadata_here_core::ExternalTools::none();
            let input = Input { bytes: &bytes, path: std::path::Path::new("broken.jpg"), format: FileFormat::Jpeg, tools: &tools };
            assert!(matches!(JpegHandler.inspect(&input), Err(Error::Malformed { .. })), "{bytes:?}");
        }
    }
}

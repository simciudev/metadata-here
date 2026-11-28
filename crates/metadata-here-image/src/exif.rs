//! EXIF blocks, which are small TIFF structures, read with kamadak-exif.

use exif::{Context, Exif, Field, In, Reader, Tag, Value};
use metadata_here_core::Entry;

const STRUCTURAL: [Tag; 26] = [
    Tag::ExifIFDPointer,
    Tag::GPSInfoIFDPointer,
    Tag::InteropIFDPointer,
    Tag::JPEGInterchangeFormat,
    Tag::JPEGInterchangeFormatLength,
    Tag::ImageWidth,
    Tag::ImageLength,
    Tag::BitsPerSample,
    Tag::Compression,
    Tag::PhotometricInterpretation,
    Tag::StripOffsets,
    Tag::StripByteCounts,
    Tag::RowsPerStrip,
    Tag::PlanarConfiguration,
    Tag::SamplesPerPixel,
    Tag::ResolutionUnit,
    Tag::XResolution,
    Tag::YResolution,
    Tag::YCbCrPositioning,
    Tag::YCbCrSubSampling,
    Tag::ExifVersion,
    Tag::FlashpixVersion,
    Tag::ColorSpace,
    Tag::ComponentsConfiguration,
    Tag::PixelXDimension,
    Tag::PixelYDimension,
];

/// Tags that only describe how pixels are stored, so a clean file reads as clean.
pub fn is_structural(tag: Tag) -> bool {
    tag.context() == Context::Interop || STRUCTURAL.contains(&tag)
}

/// Lists the metadata in an EXIF block given as raw TIFF bytes.
pub fn entries(tiff: &[u8]) -> Vec<Entry> {
    let Some(exif) = read(tiff) else {
        return vec![Entry::binary("EXIF", "ExifData", tiff.len())];
    };
    let little_endian = tiff.starts_with(b"II");
    exif.fields().filter_map(|field| entry(&exif, field, little_endian)).collect()
}

/// The primary image's orientation flag, if the block has one.
pub fn orientation(tiff: &[u8]) -> Option<u16> {
    let exif = read(tiff)?;
    let value = exif.get_field(Tag::Orientation, In::PRIMARY)?.value.get_uint(0)?;
    u16::try_from(value).ok()
}

/// A minimal big-endian TIFF structure holding only IFD0 Orientation.
pub fn orientation_block(orientation: u16) -> Vec<u8> {
    let mut block = b"MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01".to_vec();
    block.extend_from_slice(&orientation.to_be_bytes());
    block.extend_from_slice(&[0; 6]);
    block
}

/// A readable name for a tag, including common Windows and DNG tags.
pub fn tag_name(tag: Tag) -> String {
    let name = match (tag.context(), tag.number()) {
        (Context::Tiff, 18246) => "Rating",
        (Context::Tiff, 18249) => "RatingPercent",
        (Context::Tiff, 40091) => "XPTitle",
        (Context::Tiff, 40092) => "XPComment",
        (Context::Tiff, 40093) => "XPAuthor",
        (Context::Tiff, 40094) => "XPKeywords",
        (Context::Tiff, 40095) => "XPSubject",
        (Context::Tiff, 50708) => "UniqueCameraModel",
        (Context::Tiff, 50735) => "CameraSerialNumber",
        (Context::Tiff, 50740) => "DNGPrivateData",
        (Context::Tiff, 50827) => "OriginalRawFileName",
        _ => return tag.to_string(),
    };
    name.to_string()
}

/// Formats a decoded value, preferring plain text over quoted debug output.
pub fn display(tag: Tag, value: Value, little_endian: bool) -> String {
    text(tag, &value, little_endian).unwrap_or_else(|| Field { tag, ifd_num: In::PRIMARY, value }.display_value().with_unit(()).to_string())
}

/// Formats a field with the units its sibling tags define.
pub fn display_field(exif: &Exif, field: &Field, little_endian: bool) -> String {
    text(field.tag, &field.value, little_endian).unwrap_or_else(|| field.display_value().with_unit(exif).to_string())
}

fn read(tiff: &[u8]) -> Option<Exif> {
    let mut reader = Reader::new();
    reader.continue_on_error(true);
    reader.read_raw(tiff.to_vec()).or_else(|error| error.distill_partial_result(|_| {})).ok()
}

fn entry(exif: &Exif, field: &Field, little_endian: bool) -> Option<Entry> {
    if field.ifd_num != In::PRIMARY {
        let length = field.value.get_uint(0).unwrap_or(0) as usize;
        return (field.tag == Tag::JPEGInterchangeFormatLength).then(|| Entry::binary("EXIF", "ThumbnailImage", length));
    }
    if is_structural(field.tag) {
        return None;
    }
    if field.tag == Tag::MakerNote {
        return Some(Entry::binary("MakerNotes", "MakerNote", byte_len(&field.value)));
    }
    let source = if field.tag.context() == Context::Gps { "GPS" } else { "EXIF" };
    let value = display_field(exif, field, little_endian);
    Some(Entry::new(source, tag_name(field.tag), value))
}

fn byte_len(value: &Value) -> usize {
    match value {
        Value::Byte(bytes) | Value::Undefined(bytes, _) => bytes.len(),
        _ => 0,
    }
}

fn text(tag: Tag, value: &Value, little_endian: bool) -> Option<String> {
    match value {
        Value::Ascii(parts) => Some(parts.iter().map(|part| String::from_utf8_lossy(part).into_owned()).collect::<Vec<_>>().join("; ")),
        Value::Byte(bytes) if tag.context() == Context::Tiff && (40091..=40095).contains(&tag.number()) => {
            Some(utf16(bytes, little_endian))
        }
        _ => None,
    }
}

fn utf16(bytes: &[u8], little_endian: bool) -> String {
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|pair| if little_endian { u16::from_le_bytes([pair[0], pair[1]]) } else { u16::from_be_bytes([pair[0], pair[1]]) })
        .collect();
    String::from_utf16_lossy(&units).trim_end_matches('\0').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures;
    use metadata_here_core::Category;

    #[test]
    fn reads_device_time_gps_maker_notes_and_thumbnail() {
        for little_endian in [true, false] {
            let entries = entries(&fixtures::exif_tiff(little_endian, 6));
            let find = |key: &str| entries.iter().find(|e| e.key() == key).unwrap_or_else(|| panic!("missing {key}"));
            assert_eq!(find("EXIF:Make").value, "Canon");
            assert_eq!(find("EXIF:Make").category, Category::Device);
            assert_eq!(find("EXIF:DateTimeOriginal").category, Category::Time);
            assert_eq!(find("GPS:GPSLatitude").category, Category::Location);
            assert_eq!(find("EXIF:Orientation").category, Category::Orientation);
            assert_eq!(find("MakerNotes:MakerNote").category, Category::Device);
            assert_eq!(find("EXIF:ThumbnailImage").category, Category::Thumbnail);
            assert_eq!(find("EXIF:XPAuthor").value, "Ada");
            assert!(entries.iter().all(|e| e.name != "ExifIFDPointer" && e.name != "XResolution"));
        }
    }

    #[test]
    fn orientation_block_round_trips() {
        assert_eq!(orientation(&orientation_block(6)), Some(6));
        let entries = entries(&orientation_block(8));
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].category, Category::Orientation);
    }

    #[test]
    fn garbage_is_reported_without_panicking() {
        assert!(entries(b"MM\0*garbage").len() <= 1);
        assert_eq!(entries(b"nonsense").len(), 1);
        assert_eq!(orientation(b"nonsense"), None);
    }
}

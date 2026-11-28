//! Vorbis comments, shared by FLAC and Ogg.

use metadata_here_core::{Category, Entry};

use crate::read;

#[derive(Debug, Default)]
pub(crate) struct Comments {
    pub(crate) vendor: String,
    pub(crate) fields: Vec<(String, String)>,
}

impl Comments {
    pub(crate) fn entries(&self, source: &str) -> Vec<Entry> {
        let mut entries = Vec::new();
        if !self.vendor.is_empty() {
            entries.push(Entry::new(source, "Vendor", &self.vendor).with_category(Category::Software));
        }
        for (name, value) in &self.fields {
            let _ = name;
            let upper = name.to_ascii_uppercase();
            entries.push(if upper == "METADATA_BLOCK_PICTURE" || upper == "COVERART" {
                match base64_decode(value).and_then(|data| picture(&data)) {
                    Some((kind, len)) => Entry::binary(source, format!("Cover art ({kind})"), len),
                    None => Entry::binary(source, "Cover art", value.len()),
                }
            } else if upper == "COVERARTMIME" {
                Entry::new(source, "Cover art type", value).with_category(Category::Embedded)
            } else {
                Entry::new(source, label_for(&upper, name), value)
            });
        }
        entries
    }
}

/// Parses the comment list that follows the vendor length field.
pub(crate) fn parse(data: &[u8]) -> Option<Comments> {
    let vendor_len = read::u32_le(data, 0)? as usize;
    let vendor = crate::text::utf8(read::bytes(data, 4, vendor_len)?);
    let count_at = 4 + vendor_len;
    let count = read::u32_le(data, count_at)? as usize;
    let mut at = count_at + 4;
    let mut fields = Vec::new();
    for _ in 0..count.min(65_536) {
        let len = read::u32_le(data, at)? as usize;
        let field = read::bytes(data, at + 4, len)?;
        at += 4 + len;
        let Some(separator) = memchr::memchr(b'=', field) else {
            continue;
        };
        fields.push((crate::text::utf8(&field[..separator]), crate::text::utf8(&field[separator + 1..])));
    }
    Some(Comments { vendor, fields })
}

/// A comment list with no vendor string and no fields: `vendor_len`, `count`.
pub(crate) fn empty() -> Vec<u8> {
    vec![0, 0, 0, 0, 0, 0, 0, 0]
}

fn label_for(upper: &str, raw: &str) -> String {
    let label = match upper {
        "TITLE" => "Title",
        "ARTIST" => "Artist",
        "ALBUM" => "Album",
        "ALBUMARTIST" => "Album artist",
        "DATE" => "Date",
        "ENCODER" => "Encoder",
        "COMMENT" => "Comment",
        "DESCRIPTION" => "Description",
        "COMPOSER" => "Composer",
        "PERFORMER" => "Performer",
        "GENRE" => "Genre",
        "TRACKNUMBER" => "Track number",
        "DISCNUMBER" => "Disc number",
        "COPYRIGHT" => "Copyright",
        "LICENSE" => "License",
        "ORGANIZATION" => "Organization",
        "LOCATION" => "Location",
        "CONTACT" => "Contact",
        "ISRC" => "ISRC",
        "LYRICS" => "Lyrics",
        "REPLAYGAIN_TRACK_GAIN" => "ReplayGain track gain",
        _ => return raw.to_string(),
    };
    label.to_string()
}

fn picture(data: &[u8]) -> Option<(&'static str, usize)> {
    let kind = read::u32_be(data, 37)?;
    let label = match kind {
        3 => "front cover",
        4 => "back cover",
        6 => "leaflet",
        0x11 => "illustration",
        _ => "picture",
    };
    Some((label, data.len()))
}

fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let mut accumulator = 0u32;
    let mut bits = 0;
    for byte in text.bytes().filter(|b| !b.is_ascii_whitespace()) {
        if byte == b'=' {
            break;
        }
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        };
        accumulator = accumulator << 6 | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((accumulator >> bits) as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_decodes_pictures() {
        let mut data = 3u32.to_le_bytes().to_vec();
        data.extend_from_slice(b"ref");
        data.extend_from_slice(&2u32.to_le_bytes());
        for field in [b"ARTIST=Ada Lov".as_slice(), b"TITLE=One"] {
            data.extend_from_slice(&(field.len() as u32).to_le_bytes());
            data.extend_from_slice(field);
        }
        let comments = parse(&data).unwrap();
        assert_eq!(comments.vendor, "ref");
        assert_eq!(comments.fields, vec![("ARTIST".into(), "Ada Lov".into()), ("TITLE".into(), "One".into())]);
        assert_eq!(base64_decode("aGVsbG8=").unwrap(), b"hello");
    }
}

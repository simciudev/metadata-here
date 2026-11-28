//! ID3v2 tags (versions 2.2, 2.3 and 2.4), including any number of tags
//! stacked at the start of a file and one appended with a footer.

use memchr::memchr;
use metadata_here_core::{Entry, Error, FileFormat, Result};

use crate::{read, text};

const HEADER_LEN: usize = 10;
const FOOTER_LEN: usize = 10;

/// An ID3v2 tag found in a file and the properties it carries.
#[derive(Debug)]
pub(crate) struct Tag {
    pub(crate) start: usize,
    pub(crate) end: usize,
    pub(crate) entries: Vec<Entry>,
}

pub(crate) fn tag_at(data: &[u8], at: usize, format: FileFormat) -> Result<Option<Tag>> {
    let Some(header) = read::bytes(data, at, HEADER_LEN) else {
        return Ok(None);
    };
    if &header[..3] != b"ID3" {
        return Ok(None);
    }
    let version = header[3];
    if !(2..=4).contains(&version) {
        return Err(Error::malformed(format, format!("unsupported ID3v2 version {version}.{}", header[4])));
    }
    let size = syncsafe(&header[6..10]).ok_or_else(|| Error::malformed(format, "ID3v2 tag size is not sync-safe"))?;
    let footer = version == 4 && header[5] & 0x10 != 0;
    let body_at = at + HEADER_LEN;
    let body_end = body_at
        .checked_add(size)
        .filter(|&end| end <= data.len())
        .ok_or_else(|| Error::malformed(format, "ID3v2 tag runs past the end of the file"))?;
    let end = body_end + if footer { FOOTER_LEN } else { 0 };
    if end > data.len() {
        return Err(Error::malformed(format, "ID3v2 footer runs past the end of the file"));
    }

    let body = &data[body_at..body_end];
    let body = if version < 4 && header[5] & 0x80 != 0 { deunsynchronise(body) } else { body.to_vec() };
    let entries = frames(&body, version, header[5], format)?;
    Ok(Some(Tag { start: at, end, entries }))
}

/// An ID3v2 tag appended with a footer, ending exactly at `end`.
pub(crate) fn appended_at(data: &[u8], end: usize, format: FileFormat) -> Result<Option<Tag>> {
    if end < HEADER_LEN + FOOTER_LEN || read::bytes(data, end - FOOTER_LEN, 3) != Some(b"3DI") {
        return Ok(None);
    }
    let footer = &data[end - FOOTER_LEN..end];
    let size = syncsafe(&footer[6..10]).ok_or_else(|| Error::malformed(format, "ID3v2 footer size is not sync-safe"))?;
    let total = HEADER_LEN
        .checked_add(size)
        .and_then(|total| total.checked_add(FOOTER_LEN))
        .filter(|&total| total <= end)
        .ok_or_else(|| Error::malformed(format, "appended ID3v2 tag runs past the start of the file"))?;
    let start = end - total;
    Ok(tag_at(data, start, format)?.map(|tag| Tag { end, ..tag }))
}

/// The entries of a standalone ID3v2 tag body, without a header.
pub(crate) fn tag_body(body: &[u8]) -> Option<Vec<Entry>> {
    if body.len() < HEADER_LEN + 3 || &body[..3] != b"ID3" {
        return None;
    }
    let version = body[3];
    if !(2..=4).contains(&version) {
        return None;
    }
    let size = syncsafe(&body[6..10])?;
    let content = body.get(HEADER_LEN..HEADER_LEN + size)?;
    let content = if version < 4 && body[5] & 0x80 != 0 { deunsynchronise(content) } else { content.to_vec() };
    frames(&content, version, body[5], FileFormat::Wav).ok()
}

fn syncsafe(bytes: &[u8]) -> Option<usize> {
    let bytes: [u8; 4] = bytes.try_into().ok()?;
    if bytes.iter().any(|&b| b >= 0x80) {
        return None;
    }
    Some(bytes.into_iter().fold(0, |acc, b| acc << 7 | usize::from(b & 0x7F)))
}

fn deunsynchronise(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    let mut at = 0;
    while at < data.len() {
        out.push(data[at]);
        at += if data[at] == 0xFF && data.get(at + 1) == Some(&0) { 2 } else { 1 };
    }
    out
}

fn frames(body: &[u8], version: u8, flags: u8, format: FileFormat) -> Result<Vec<Entry>> {
    let id_len = if version == 2 { 3 } else { 4 };
    let size_len = if version == 2 { 3 } else { 4 };
    let flags_len = if version == 2 { 0 } else { 2 };
    let header_len = id_len + size_len + flags_len;
    let mut at = if flags & 0x40 != 0 { extended_header_len(body, version) } else { 0 };
    let mut entries = Vec::new();

    while at + header_len <= body.len() {
        let id = &body[at..at + id_len];
        if id.iter().all(|&b| b == 0) {
            break;
        }
        let size = match version {
            2 => usize::from(body[at + 3])
                .checked_shl(16)
                .and_then(|size| size.checked_add(usize::from(body[at + 4]) << 8))
                .and_then(|size| size.checked_add(usize::from(body[at + 5]))),
            3 => read::u32_be(body, at + 4).map(|size| size as usize),
            _ => syncsafe(&body[at + 4..at + 8]),
        };
        let Some(size) = size else {
            return Err(Error::malformed(format, "ID3v2 frame has an unreadable size"));
        };
        let data_at = at + header_len;
        let Some(payload) = read::bytes(body, data_at, size) else {
            break;
        };
        if let Some(entry) = frame_entry(id, payload, version, body.get(at + 9).copied().unwrap_or(0)) {
            entries.push(entry);
        }
        at = data_at + size;
    }
    Ok(entries)
}

fn extended_header_len(body: &[u8], version: u8) -> usize {
    match version {
        3 => read::u32_be(body, 0).map_or(0, |size| size as usize + 4),
        _ => syncsafe(body.get(..4).unwrap_or(&[0xFF; 4])).unwrap_or_default(),
    }
}

fn frame_entry(id: &[u8], payload: &[u8], version: u8, format_flags: u8) -> Option<Entry> {
    let id = std::str::from_utf8(id).ok()?;
    let grouped = if version == 3 { format_flags & 0x20 != 0 } else { format_flags & 0x40 != 0 };
    let payload = if grouped { payload.get(1..)? } else { payload };
    let payload = if version >= 4 && format_flags & 0x02 != 0 { deunsynchronise(payload.get(4..)?) } else { payload.to_vec() };
    let payload = payload.as_slice();
    let source = "ID3";
    let entry = match id {
        "TXXX" | "TXX" => {
            let (description, value) = split(payload, 1)?;
            Entry::new(source, format!("User defined text: {description}"), value)
        }
        "WXXX" | "WXX" => {
            let (description, value) = split(payload, 1)?;
            Entry::new(source, format!("User defined URL: {description}"), value)
        }
        "COMM" | "COM" => {
            let language = payload.get(1..4).map(text::latin1).unwrap_or_default();
            let (description, comment) = split(payload, 4)?;
            let label =
                if description.is_empty() { format!("Comment ({language})") } else { format!("Comment ({language}): {description}") };
            Entry::new(source, label, comment)
        }
        "USLT" | "ULT" => {
            let (_, lyrics) = split(payload, 4)?;
            Entry::new(source, "Lyrics", lyrics).with_category(metadata_here_core::Category::Description)
        }
        "APIC" | "PIC" => {
            let (kind, image) = picture(payload, version == 2);
            Entry::binary(source, format!("Cover art ({kind})"), image)
        }
        "GEOB" | "GEO" => Entry::binary(source, "Embedded object", payload.len()),
        "PRIV" | "UFID" => {
            let owner_at = if id == "PRIV" { 1 } else { 0 };
            let owner = text::latin1(text::until_nul(payload.get(owner_at..)?));
            match text::printable(payload) {
                Some(value) => Entry::new(source, format!("Private data ({owner})"), value),
                None => Entry::binary(source, format!("Private data ({owner})"), payload.len()),
            }
        }
        "CHAP" | "CTOC" => Entry::binary(source, if id == "CHAP" { "Chapter" } else { "Chapter table of contents" }, payload.len()),
        "MCDI" | "MLLT" | "SYLT" | "ETCO" | "RVA2" | "RVAD" | "EQUA" | "EQU2" => Entry::binary(source, label_for(id), payload.len()),
        _ if payload.is_empty() => return None,
        _ if id.starts_with('T') => Entry::new(source, label_for(id), decode_text(*payload.first()?, payload.get(1..)?)),
        _ if id.starts_with('W') => Entry::new(source, label_for(id), text::latin1(payload)),
        _ => match text::printable(payload) {
            Some(value) => Entry::new(source, label_for(id), value),
            None => Entry::binary(source, label_for(id), payload.len()),
        },
    };
    Some(entry)
}

/// Returns the picture kind and the length of the image data.
fn picture(payload: &[u8], v22: bool) -> (&'static str, usize) {
    let after_encoding = payload.get(1..).unwrap_or_default();
    let (kind_at, data_at) = if v22 {
        (1, 4)
    } else {
        let mime_end = memchr(0, after_encoding).unwrap_or(after_encoding.len());
        (1 + mime_end + 1, 1 + mime_end + 1 + 1)
    };
    let kind = match payload.get(kind_at) {
        Some(0) => "other",
        Some(3) => "front cover",
        Some(4) => "back cover",
        Some(6) => "leaflet",
        Some(0x11) => "illustration",
        _ => "picture",
    };
    (kind, payload.len().saturating_sub(data_at))
}

fn decode_text(encoding: u8, data: &[u8]) -> String {
    let decoded = match encoding {
        0 => text::latin1(data),
        1 => text::utf16_bom(data),
        2 => text::utf16(data, true),
        _ => text::utf8(data),
    };
    decoded.split('\0').filter(|part| !part.trim().is_empty()).collect::<Vec<_>>().join("; ")
}

/// Reads an encoding byte, then a terminated description and the value after it.
fn split(payload: &[u8], description_at: usize) -> Option<(String, String)> {
    let encoding = *payload.first()?;
    let (description, value) = split_encoded(encoding, payload.get(description_at..)?);
    Some((description, decode_text(encoding, value)))
}

fn split_encoded(encoding: u8, data: &[u8]) -> (String, &[u8]) {
    match encoding {
        1 | 2 => {
            let mut at = 0;
            while at + 1 < data.len() {
                if data[at] == 0 && data[at + 1] == 0 {
                    return (decode_text(encoding, &data[..at]), &data[at + 2..]);
                }
                at += 2;
            }
            (decode_text(encoding, data), &[])
        }
        _ => match memchr(0, data) {
            Some(end) => (decode_text(encoding, &data[..end]), &data[end + 1..]),
            None => (decode_text(encoding, data), &[]),
        },
    }
}

fn label_for(id: &str) -> String {
    let label = match id {
        "TIT2" | "TT2" => "Title",
        "TPE1" | "TP1" => "Artist",
        "TPE2" | "TP2" => "Album artist",
        "TALB" | "TAL" => "Album",
        "TDRC" | "TYER" | "TYE" => "Recording time",
        "TDRL" => "Release time",
        "TENC" | "TEN" => "Encoded by",
        "TSSE" | "TSS" => "Encoder settings",
        "TCOP" | "TCR" => "Copyright",
        "TPUB" | "TPB" => "Publisher",
        "TCON" | "TCO" => "Genre",
        "TRCK" | "TRK" => "Track number",
        "TPOS" => "Disc number",
        "TCOM" | "TCM" => "Composer",
        "TEXT" => "Lyricist",
        "TBPM" => "Tempo",
        "TKEY" => "Initial key",
        "TLAN" => "Language",
        "TMED" => "Media type",
        "TSRC" => "ISRC",
        "TIT1" => "Grouping",
        "TIT3" => "Subtitle",
        "TSOA" => "Album sort order",
        "TSOP" => "Artist sort order",
        "TSOT" => "Title sort order",
        "TOPE" => "Original artist",
        "TOWN" => "File owner",
        "TDOR" | "TORY" => "Original release time",
        "TDEN" => "Encoding time",
        "TDTG" => "Tagging time",
        "WOAR" => "Artist URL",
        "WOAF" => "File URL",
        "WCOM" => "Commercial URL",
        "MCDI" => "Music CD identifier",
        "SYLT" => "Synchronised lyrics",
        "ETCO" => "Event timing",
        "RVA2" | "RVAD" => "Relative volume",
        "EQUA" | "EQU2" => "Equalisation",
        "MLLT" => "MPEG location lookup",
        "UFID" => "Unique file identifier",
        other => return other.to_string(),
    };
    label.to_string()
}

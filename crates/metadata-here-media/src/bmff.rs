//! ISO base media files: MP4, MOV and M4A.
//!
//! Metadata boxes become `free` boxes of identical size, so chunk offsets in
//! `stco` and `co64` stay valid. Container timestamps are zeroed in place.

use std::io::Write;
use std::ops::Range;

use metadata_here_core::{Category, Entry, Error, FileFormat, FormatHandler, Input, Result, SanitizeOptions, Sanitized};

use crate::patch::Patch;
use crate::remux::{self, Extras};
use crate::time::format_unix;
use crate::{embedded, read, text};

const XMP_UUID: [u8; 16] = [0xBE, 0x7A, 0xCF, 0xCB, 0x97, 0xA9, 0x42, 0xE8, 0x9C, 0x71, 0x99, 0x94, 0x91, 0xE3, 0xAF, 0xAC];
const EPOCH_1904: i64 = 2_082_844_800;
const VIDEO: &[u8; 4] = b"vide";
const AUDIO: &[u8; 4] = b"soun";

pub struct IsoBmffHandler;

impl FormatHandler for IsoBmffHandler {
    fn name(&self) -> &'static str {
        "isobmff"
    }

    fn formats(&self) -> &'static [FileFormat] {
        &[FileFormat::Mp4, FileFormat::Mov, FileFormat::M4a]
    }

    fn inspect(&self, input: &Input<'_>) -> Result<Vec<Entry>> {
        Ok(plan(input.bytes, input.format)?.entries)
    }

    fn sanitize(&self, input: &Input<'_>, out: &mut dyn Write, _: &SanitizeOptions) -> Result<Sanitized> {
        let found = plan(input.bytes, input.format)?;
        let mut notes = Vec::new();
        if found.tracks.total() > 0 {
            if let Some(remuxed) = remux::run(input)? {
                let remuxed_plan = plan(&remuxed.bytes, input.format)?;
                crate::patch::write(&remuxed.bytes, remuxed_plan.patches, out)?;
                notes.push(format!("Removed {} with an ffmpeg remux.", found.tracks.describe()));
                return Ok(Sanitized { notes, ..Default::default() });
            }
            notes.push(found.tracks.advice());
        }
        crate::patch::write(input.bytes, found.patches, out)?;
        Ok(Sanitized { notes, ..Default::default() })
    }
}

struct Plan {
    patches: Vec<Patch>,
    entries: Vec<Entry>,
    tracks: Extras,
}

fn plan(data: &[u8], format: FileFormat) -> Result<Plan> {
    let mut plan = Plan { patches: Vec::new(), entries: Vec::new(), tracks: Extras::default() };
    for node in nodes(data, 0..data.len(), format)? {
        match &node.kind {
            b"moov" => collect_moov(data, &node, format, &mut plan)?,
            b"meta" | b"udta" => remove(data, &node, format, &mut plan)?,
            b"uuid" => collect_uuid(data, &node, &mut plan),
            _ => {}
        }
    }
    Ok(plan)
}

fn collect_moov(data: &[u8], node: &Node, format: FileFormat, plan: &mut Plan) -> Result<()> {
    for child in nodes(data, node.body.clone(), format)? {
        match &child.kind {
            b"mvhd" => times(data, &child, "Movie", plan),
            b"trak" => collect_trak(data, &child, format, plan)?,
            b"udta" | b"meta" => remove(data, &child, format, plan)?,
            b"uuid" => collect_uuid(data, &child, plan),
            _ => {}
        }
    }
    Ok(())
}

fn collect_trak(data: &[u8], node: &Node, format: FileFormat, plan: &mut Plan) -> Result<()> {
    for child in nodes(data, node.body.clone(), format)? {
        match &child.kind {
            b"tkhd" => times(data, &child, "Track", plan),
            b"mdia" => {
                for media in nodes(data, child.body.clone(), format)? {
                    match &media.kind {
                        b"mdhd" => times(data, &media, "Media", plan),
                        b"hdlr" => handler(data, &media, plan),
                        _ => {}
                    }
                }
            }
            b"udta" | b"meta" => remove(data, &child, format, plan)?,
            b"uuid" => collect_uuid(data, &child, plan),
            _ => {}
        }
    }
    Ok(())
}

fn handler(data: &[u8], node: &Node, plan: &mut Plan) {
    let Some(kind) = read::array::<4>(data, node.body.start + 8) else {
        return;
    };
    if &kind == VIDEO || &kind == AUDIO {
        return;
    }
    let code = text::latin1(&kind);
    let (label, category) = match &kind {
        b"gpmd" | b"camm" | b"mebx" | b"meta" => ("GPS data track", Category::Location),
        b"text" | b"sbtl" | b"subt" => ("Subtitle track", Category::Embedded),
        b"tmcd" => ("Timecode track", Category::Time),
        _ => ("Metadata track", Category::Embedded),
    };
    let entry = Entry::new("MP4", format!("{label} ({code})"), "removed only by a remux").with_category(category);
    plan.entries.push(entry);
    match category {
        Category::Location => plan.tracks.data += 1,
        _ => plan.tracks.subtitle += 1,
    }
}

fn times(data: &[u8], node: &Node, owner: &str, plan: &mut Plan) {
    let version = data.get(node.body.start).copied().unwrap_or_default();
    let (width, at) = if version == 1 { (8, node.body.start + 4) } else { (4, node.body.start + 4) };
    for (index, label) in [(0, "Creation time"), (1, "Modification time")] {
        let field = at + index * width;
        let value = if width == 8 { read::u64_be(data, field) } else { read::u32_be(data, field).map(u64::from) };
        let Some(value) = value else {
            return;
        };
        if value == 0 {
            continue;
        }
        let seconds = (value as i64).saturating_sub(EPOCH_1904);
        let entry = Entry::new("MP4", format!("{owner} {label}"), format_unix(seconds)).with_category(Category::Time);
        if plan.entries.iter().any(|known| known.key() == entry.key()) {
            continue;
        }
        plan.entries.push(entry);
        plan.patches.push(Patch::zeroed(field, field + width));
    }
}

fn collect_uuid(data: &[u8], node: &Node, plan: &mut Plan) {
    let body = data.get(node.body.clone()).unwrap_or_default();
    if node.uuid == Some(XMP_UUID) {
        plan.entries.extend(embedded::xmp(body));
        plan.patches.push(Patch::new(node.start + 4, node.end, b"free".to_vec()));
    } else if memchr::memmem::find(body, b"jumb").is_some() || memchr::memmem::find(body, b"c2pa").is_some() {
        plan.entries.extend(embedded::c2pa(body));
        plan.patches.push(Patch::new(node.start + 4, node.end, b"free".to_vec()));
    }
}

fn remove(data: &[u8], node: &Node, format: FileFormat, plan: &mut Plan) -> Result<()> {
    collect_entries(data, node, format, plan)?;
    plan.patches.push(Patch::new(node.start + 4, node.end, b"free".to_vec()));
    Ok(())
}

/// The child boxes of `node`. The `meta` box is a full box, so its children
/// start after its version and flags.
fn children_of(data: &[u8], node: &Node, format: FileFormat) -> Result<Vec<Node>> {
    let start = if &node.kind == b"meta" { node.body.start + 4 } else { node.body.start };
    nodes(data, start..node.body.end, format)
}

fn collect_entries(data: &[u8], node: &Node, format: FileFormat, plan: &mut Plan) -> Result<()> {
    let children = children_of(data, node, format)?;
    let keys = children.iter().find(|child| &child.kind == b"keys").and_then(|child| keys_of(data, child));
    for child in &children {
        match &child.kind {
            b"ilst" => ilst_entries(data, child, keys.as_deref(), format, plan)?,
            b"meta" => collect_entries(data, child, format, plan)?,
            b"udta" => collect_entries(data, child, format, plan)?,
            [b'\xA9', ..] => {
                if let Some(value) = text_atom(data, child) {
                    plan.entries.push(Entry::new("UserData", user_data_label(&child.kind), value));
                }
            }
            b"chpl" | b"chpa" => chapters(data, child, plan),
            b"loci" => location(data, child, plan),
            b"uuid" => collect_uuid(data, child, plan),
            _ => {}
        }
    }
    Ok(())
}

fn keys_of(data: &[u8], node: &Node) -> Option<Vec<String>> {
    let count = read::u32_be(data, node.body.start + 4)? as usize;
    let mut keys = Vec::new();
    let mut at = node.body.start + 8;
    for _ in 0..count.min(4096) {
        let size = read::u32_be(data, at)? as usize;
        if size < 8 || at + size > node.body.end {
            break;
        }
        keys.push(text::utf8(&data[at + 8..at + size]));
        at += size;
    }
    Some(keys)
}

fn ilst_entries(data: &[u8], node: &Node, keys: Option<&[String]>, format: FileFormat, plan: &mut Plan) -> Result<()> {
    for item in nodes(data, node.body.clone(), format)? {
        let name = match &item.kind {
            b"----" => freeform_name(data, &item, format),
            kind => match keys {
                Some(keys) => {
                    let index = u32::from_be_bytes(*kind) as usize;
                    keys.get(index.wrapping_sub(1)).cloned().unwrap_or_else(|| text::latin1(kind))
                }
                None => item_label(kind),
            },
        };
        for value in data_values(data, &item, format)? {
            let entry = match value {
                Value::Text(text) => Entry::new("ItemList", &name, text),
                Value::Number(number) => Entry::new("ItemList", &name, number.to_string()),
                Value::Binary(len) => Entry::binary("ItemList", &name, len),
            };
            plan.entries.push(entry);
        }
    }
    Ok(())
}

fn freeform_name(data: &[u8], node: &Node, format: FileFormat) -> String {
    let mut mean = String::new();
    let mut name = String::new();
    for child in nodes(data, node.body.clone(), format).unwrap_or_default() {
        match &child.kind {
            b"mean" => mean = text::utf8(&data[child.body.start + 4..child.body.end]),
            b"name" => name = text::utf8(&data[child.body.start + 4..child.body.end]),
            _ => {}
        }
    }
    format!("{mean}:{name}")
}

enum Value {
    Text(String),
    Number(i64),
    Binary(usize),
}

fn data_values(data: &[u8], item: &Node, format: FileFormat) -> Result<Vec<Value>> {
    let mut values = Vec::new();
    for child in nodes(data, item.body.clone(), format)? {
        if &child.kind != b"data" {
            continue;
        }
        let kind = read::u32_be(data, child.body.start).unwrap_or_default();
        let payload = data.get(child.body.start + 8..child.body.end).unwrap_or_default();
        values.push(match kind {
            1 => match text::printable(payload) {
                Some(text) => Value::Text(text),
                None => Value::Binary(payload.len()),
            },
            2 => Value::Text(crate::text::utf16_bom(payload)),
            21 | 22 if payload.len() <= 8 => Value::Number(integer(payload)),
            _ => Value::Binary(payload.len()),
        });
    }
    Ok(values)
}

fn integer(payload: &[u8]) -> i64 {
    payload.iter().fold(0i64, |acc, &byte| acc << 8 | i64::from(byte))
}

fn text_atom(data: &[u8], node: &Node) -> Option<String> {
    let text = read::bytes(data, node.body.start + 4, node.body.end - node.body.start - 4)?;
    text::printable(text)
}

fn chapters(data: &[u8], node: &Node, plan: &mut Plan) {
    let body = &data[node.body.clone()];
    let count = body.get(8).copied().unwrap_or_default() as usize;
    let mut at = 9;
    for _ in 0..count {
        let Some(start) = read::u64_be(body, at) else {
            break;
        };
        let Some(title_len) = body.get(at + 8).copied().map(usize::from) else {
            break;
        };
        let Some(title) = read::bytes(body, at + 9, title_len) else {
            break;
        };
        plan.entries.push(Entry::new("MP4", format!("Chapter at {}", crate::time::format_offset(start / 10_000)), text::utf8(title)));
        at += 9 + title_len;
    }
}

/// The 3GPP location box: a place the recording device wrote into the file.
fn location(data: &[u8], node: &Node, plan: &mut Plan) {
    let body = data.get(node.body.clone()).unwrap_or_default();
    let mut at = 6;
    let Some(role_end) = read::bytes(body, at, body.len().saturating_sub(at)).and_then(|rest| memchr::memchr(0, rest)) else {
        return;
    };
    let name = text::utf8(&body[at..at + role_end]);
    at += role_end + 2;
    let (Some(longitude), Some(latitude), Some(altitude)) = (fixed(body, at), fixed(body, at + 4), fixed(body, at + 8)) else {
        return;
    };
    let value = format!("{latitude:.4}, {longitude:.4}, {altitude:.4} m");
    let value = if name.is_empty() { value } else { format!("{name}: {value}") };
    plan.entries.push(Entry::new("MP4", "Location (loci)", value).with_category(Category::Location));
}

fn fixed(body: &[u8], at: usize) -> Option<f64> {
    read::u32_be(body, at).map(|value| f64::from(value as i32) / 65_536.0)
}

fn item_label(kind: &[u8; 4]) -> String {
    let label = match kind {
        b"\xA9nam" => "Title",
        b"\xA9ART" => "Artist",
        b"\xA9alb" => "Album",
        b"aART" => "Album artist",
        b"\xA9day" => "Date",
        b"\xA9too" => "Software",
        b"\xA9xyz" => "GPS location",
        b"\xA9cmt" => "Comment",
        b"\xA9wrt" => "Composer",
        b"\xA9gen" | b"gnre" => "Genre",
        b"\xA9cpy" => "Copyright",
        b"\xA9mak" => "Make",
        b"\xA9mod" => "Model",
        b"\xA9swr" => "Software",
        b"\xA9enc" => "Encoded by",
        b"\xA9inf" => "Comment",
        b"\xA9prd" => "Producer",
        b"\xA9dir" => "Director",
        b"\xA9aut" => "Artist",
        b"\xA9grp" => "Grouping",
        b"\xA9src" => "Source",
        b"\xA9st3" => "Subtitle",
        b"\xA9lyr" => "Lyrics",
        b"covr" => "Cover art",
        b"trkn" => "Track number",
        b"disk" => "Disc number",
        b"desc" => "Description",
        b"ldes" => "Long description",
        b"purl" => "Podcast URL",
        b"keyw" => "Keywords",
        b"catg" => "Category",
        b"tvsh" => "TV show",
        b"tven" => "TV episode",
        other => return text::latin1(other),
    };
    label.to_string()
}

fn user_data_label(kind: &[u8; 4]) -> String {
    let label = match kind {
        b"\xA9mak" => "Make",
        b"\xA9mod" => "Model",
        b"\xA9swr" => "Software",
        b"\xA9xyz" => "GPS location",
        b"\xA9nam" => "Title",
        b"\xA9day" => "Date",
        b"\xA9cmt" => "Comment",
        b"\xA9des" => "Description",
        b"\xA9aut" => "Artist",
        b"\xA9src" => "Source",
        b"\xA9inf" => "Comment",
        other => return text::latin1(other),
    };
    label.to_string()
}

pub(crate) struct Node {
    pub(crate) kind: [u8; 4],
    pub(crate) uuid: Option<[u8; 16]>,
    pub(crate) start: usize,
    pub(crate) body: Range<usize>,
    pub(crate) end: usize,
}

pub(crate) fn nodes(data: &[u8], range: Range<usize>, format: FileFormat) -> Result<Vec<Node>> {
    let mut found = Vec::new();
    let mut at = range.start;
    while at + 8 <= range.end {
        let size32 = read::u32_be(data, at).unwrap_or_default();
        let kind: [u8; 4] = read::array(data, at + 4).ok_or_else(|| Error::malformed(format, "a box header is cut short"))?;
        let (size, mut header) = match size32 {
            1 => (read::u64_be(data, at + 8).ok_or_else(|| Error::malformed(format, "a 64-bit box size is cut short"))?, 16usize),
            0 => ((range.end - at) as u64, 8),
            size => (u64::from(size), 8),
        };
        let uuid = if &kind == b"uuid" {
            header += 16;
            read::array(data, at + 8)
        } else {
            None
        };
        let size = usize::try_from(size).map_err(|_| Error::malformed(format, "a box size is out of range"))?;
        let end = at.checked_add(size).filter(|&end| end <= range.end && end >= at + header).ok_or_else(|| {
            Error::malformed(format, format!("the {:?} box at byte {at} has a size that runs past its container", text::latin1(&kind)))
        })?;
        found.push(Node { kind, uuid, start: at, body: at + header..end, end });
        at = end;
    }
    Ok(found)
}

//! Matroska and WebM: metadata is replaced by Void elements of identical size,
//! so SeekHead and Cues offsets keep pointing at the same bytes.

use std::io::Write;

use metadata_here_core::{Category, Entry, Error, FileFormat, FormatHandler, Input, Result, SanitizeOptions, Sanitized};

use crate::ebml;
use crate::patch::Patch;
use crate::remux::{self, Extras};
use crate::time::{format_offset, format_unix};

const INFO: u32 = 0x1549_A966;
const TRACKS: u32 = 0x1654_AE6B;
const TAGS: u32 = 0x1254_C367;
const ATTACHMENTS: u32 = 0x1941_A469;
const CHAPTERS: u32 = 0x1043_A770;

const TITLE: u32 = 0x7BA9;
const DATE_UTC: u32 = 0x4461;
const SEGMENT_FILENAME: u32 = 0x7384;
const MUXING_APP: u32 = 0x4D80;
const WRITING_APP: u32 = 0x5741;

const TRACK_ENTRY: u32 = 0xAE;
const TRACK_TYPE: u32 = 0x83;
const TRACK_NAME: u32 = 0x536E;
const CODEC_ID: u32 = 0x86;

const TAG: u32 = 0x7373;
const SIMPLE_TAG: u32 = 0x67C8;
const TAG_NAME: u32 = 0x45A3;
const TAG_STRING: u32 = 0x4487;
const TAG_BINARY: u32 = 0x4485;

const ATTACHED_FILE: u32 = 0x61A7;
const FILE_NAME: u32 = 0x466E;
const FILE_MIME: u32 = 0x4660;
const FILE_DATA: u32 = 0x465C;

const CHAPTER_ATOM: u32 = 0xB6;
const CHAPTER_TIME_START: u32 = 0x91;
const CHAPTER_DISPLAY: u32 = 0x80;
const CHAP_STRING: u32 = 0x85;

/// The short product name written into cleaned files; short so it fits most fields whole.
const BRAND: &[u8] = b"metadata";
const MATROSKA_EPOCH: i64 = 978_307_200;
const TRACK_VIDEO: u64 = 1;
const TRACK_AUDIO: u64 = 2;
const TRACK_SUBTITLE: u64 = 0x11;

pub struct MatroskaHandler;

impl FormatHandler for MatroskaHandler {
    fn name(&self) -> &'static str {
        "matroska"
    }

    fn formats(&self) -> &'static [FileFormat] {
        &[FileFormat::Mkv, FileFormat::Webm]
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
    let tops = ebml::children(data, 0..data.len())?;
    let segment =
        tops.iter().find(|element| element.id == ebml::SEGMENT).ok_or_else(|| Error::malformed(format, "no EBML Segment element"))?;
    let mut plan = Plan { patches: Vec::new(), entries: Vec::new(), tracks: Extras::default() };
    for child in ebml::children(data, segment.data.clone())? {
        match child.id {
            INFO => info(data, &child, &mut plan)?,
            TRACKS => tracks(data, &child, &mut plan)?,
            TAGS => {
                for tag in ebml::children(data, child.data.clone())?.into_iter().filter(|element| element.id == TAG) {
                    simple_tags(data, &tag, &mut plan)?;
                }
                void(&mut plan, &child);
            }
            ATTACHMENTS => {
                for file in ebml::children(data, child.data.clone())?.into_iter().filter(|element| element.id == ATTACHED_FILE) {
                    attachment(data, &file, &mut plan)?;
                }
                void(&mut plan, &child);
            }
            CHAPTERS => {
                chapters_in(data, &child, &mut plan)?;
                void(&mut plan, &child);
            }
            ebml::CRC32 => void(&mut plan, &child),
            _ => {}
        }
    }
    Ok(plan)
}

fn info(data: &[u8], element: &ebml::Element, plan: &mut Plan) -> Result<()> {
    let mut changed = false;
    for child in ebml::children(data, element.data.clone())? {
        let value = ebml::text(data, &child);
        match child.id {
            TITLE if !value.is_empty() => {
                plan.entries.push(Entry::new("Matroska", "Title", &value).with_category(Category::Description));
                void(plan, &child);
                changed = true;
            }
            SEGMENT_FILENAME if !value.is_empty() => {
                plan.entries.push(Entry::new("Matroska", "Segment filename", &value).with_category(Category::Description));
                void(plan, &child);
                changed = true;
            }
            DATE_UTC => {
                if let Some(date) = read_date(data, &child) {
                    plan.entries.push(Entry::new("Matroska", "DateUTC", format_unix(date)).with_category(Category::Time));
                    void(plan, &child);
                    changed = true;
                }
            }
            MUXING_APP | WRITING_APP if value != anonymised(child.data.len()) => {
                let name = if child.id == MUXING_APP { "MuxingApp" } else { "WritingApp" };
                plan.entries.push(Entry::new("Matroska", name, &value).with_category(Category::Software));
                plan.patches.push(Patch::new(child.data.start, child.data.end, anonymised(child.data.len()).as_bytes().to_vec()));
            }
            ebml::CRC32 => {}
            _ => {}
        }
    }
    if changed {
        void_crc(data, element, plan)?;
    }
    Ok(())
}

/// The value written into the muxing and writing app fields: as much of
/// `metadata` as the field has room for, so the element keeps its size.
fn anonymised(len: usize) -> &'static str {
    std::str::from_utf8(&BRAND[..len.min(BRAND.len())]).unwrap_or("m")
}

fn read_date(data: &[u8], element: &ebml::Element) -> Option<i64> {
    let value = data.get(element.data.clone())?;
    if value.is_empty() || value.len() > 8 {
        return None;
    }
    let nanos = value.iter().fold(0i64, |acc, &byte| acc << 8 | i64::from(byte));
    (nanos != 0).then(|| MATROSKA_EPOCH + nanos / 1_000_000_000)
}

fn tracks(data: &[u8], element: &ebml::Element, plan: &mut Plan) -> Result<()> {
    let mut changed = false;
    for entry in ebml::children(data, element.data.clone())?.into_iter().filter(|child| child.id == TRACK_ENTRY) {
        let fields = ebml::children(data, entry.data.clone())?;
        let kind = fields.iter().find(|field| field.id == TRACK_TYPE).and_then(|field| ebml::uint(data, field));
        let codec = fields.iter().find(|field| field.id == CODEC_ID).map(|field| ebml::text(data, field)).unwrap_or_default();
        if let Some(kind) = kind.filter(|kind| *kind != TRACK_VIDEO && *kind != TRACK_AUDIO) {
            let (label, category) =
                if kind == TRACK_SUBTITLE { ("Subtitle track", Category::Embedded) } else { ("Metadata track", Category::Embedded) };
            plan.entries.push(Entry::new("Matroska", format!("{label} ({codec})"), "removed only by a remux").with_category(category));
            if kind == TRACK_SUBTITLE {
                plan.tracks.subtitle += 1;
            } else {
                plan.tracks.data += 1;
            }
        }
        for field in fields.iter().filter(|field| field.id == TRACK_NAME) {
            let name = ebml::text(data, field);
            if !name.is_empty() {
                plan.entries.push(Entry::new("Matroska", "Track name", name).with_category(Category::Description));
                void(plan, field);
                changed = true;
            }
        }
    }
    if changed {
        void_crc(data, element, plan)?;
    }
    Ok(())
}

fn simple_tags(data: &[u8], element: &ebml::Element, plan: &mut Plan) -> Result<()> {
    let children = ebml::children(data, element.data.clone())?;
    let name = children.iter().find(|child| child.id == TAG_NAME).map(|child| ebml::text(data, child)).unwrap_or_default();
    let value = children.iter().find(|child| child.id == TAG_STRING).map(|child| ebml::text(data, child));
    if let Some(value) = value.filter(|value| !value.is_empty() && !name.is_empty()) {
        plan.entries.push(Entry::new("Matroska", name, value));
    } else if let Some(len) = children.iter().find(|child| child.id == TAG_BINARY).map(ebml::Element::len) {
        plan.entries.push(Entry::binary("Matroska", name, len));
    }
    for child in children.iter().filter(|child| child.id == SIMPLE_TAG) {
        simple_tags(data, child, plan)?;
    }
    Ok(())
}

fn attachment(data: &[u8], element: &ebml::Element, plan: &mut Plan) -> Result<()> {
    let mut name = String::new();
    let mut mime = String::new();
    let mut len = 0;
    for child in ebml::children(data, element.data.clone())? {
        match child.id {
            FILE_NAME => name = ebml::text(data, &child),
            FILE_MIME => mime = ebml::text(data, &child),
            FILE_DATA => len = child.len(),
            _ => {}
        }
    }
    let label = if mime.is_empty() { format!("Attachment ({name})") } else { format!("Attachment ({name}, {mime})") };
    plan.entries.push(Entry::binary("Matroska", label, len).with_category(Category::Embedded));
    Ok(())
}

fn chapters_in(data: &[u8], element: &ebml::Element, plan: &mut Plan) -> Result<()> {
    for child in ebml::children(data, element.data.clone())? {
        if child.id == CHAPTER_ATOM {
            chapter(data, &child, plan)?;
        } else {
            chapters_in(data, &child, plan)?;
        }
    }
    Ok(())
}

fn chapter(data: &[u8], element: &ebml::Element, plan: &mut Plan) -> Result<()> {
    let mut start = 0;
    let mut title = String::new();
    for child in ebml::children(data, element.data.clone())? {
        match child.id {
            CHAPTER_TIME_START => start = ebml::uint(data, &child).unwrap_or_default(),
            CHAPTER_DISPLAY => {
                if let Some(text) = ebml::children(data, child.data.clone())?
                    .iter()
                    .find(|display| display.id == CHAP_STRING)
                    .map(|display| ebml::text(data, display))
                {
                    title = text;
                }
            }
            _ => {}
        }
    }
    if !title.is_empty() || start > 0 {
        let label = format!("Chapter at {}", format_offset(start / 1_000_000));
        plan.entries.push(Entry::new("Matroska", label, title).with_category(Category::Embedded));
    }
    Ok(())
}

fn void_crc(data: &[u8], element: &ebml::Element, plan: &mut Plan) -> Result<()> {
    for child in ebml::children(data, element.data.clone())?.into_iter().filter(|child| child.id == ebml::CRC32) {
        void(plan, &child);
    }
    Ok(())
}

fn void(plan: &mut Plan, element: &ebml::Element) {
    if let Some(head) = ebml::void(element.len()) {
        plan.patches.push(Patch::new(element.start, element.end, head));
    }
}

//! APEv1 and APEv2 tags, which end with a 32-byte item footer.

use metadata_here_core::{Category, Entry, Error, FileFormat, Result};

use crate::{read, text};

const FOOTER: &[u8; 8] = b"APETAGEX";
const FOOTER_LEN: usize = 32;

/// An APE tag ending exactly at `end`: where it starts and what it holds.
#[derive(Debug)]
pub(crate) struct Tag {
    pub(crate) start: usize,
    pub(crate) entries: Vec<Entry>,
}

pub(crate) fn tag_ending_at(data: &[u8], end: usize, format: FileFormat) -> Result<Option<Tag>> {
    if end < FOOTER_LEN || read::bytes(data, end - FOOTER_LEN, 8) != Some(&FOOTER[..]) {
        return Ok(None);
    }
    let footer = &data[end - FOOTER_LEN..end];
    let size = read::u32_le(footer, 12).unwrap_or_default() as usize;
    let count = read::u32_le(footer, 16).unwrap_or_default() as usize;
    let flags = read::u32_le(footer, 20).unwrap_or_default();
    let total = size
        .checked_add(if flags & 0x8000_0000 != 0 { FOOTER_LEN } else { 0 })
        .filter(|&total| total <= end && total >= FOOTER_LEN)
        .ok_or_else(|| Error::malformed(format, "APE tag size runs past the start of the file"))?;
    let start = end - total;
    let items = &data[start + if flags & 0x8000_0000 != 0 { FOOTER_LEN } else { 0 }..end - FOOTER_LEN];
    Ok(Some(Tag { start, entries: items_of(items, count) }))
}

fn items_of(items: &[u8], count: usize) -> Vec<Entry> {
    let mut entries = Vec::new();
    let mut at = 0;
    for _ in 0..count.min(4096) {
        let Some((value_size, flags)) = read::u32_le(items, at).zip(read::u32_le(items, at + 4)) else {
            break;
        };
        let Some(key) = read::bytes(items, at + 8, 1).and_then(|_| memchr_end(&items[at + 8..])) else {
            break;
        };
        let name = text::latin1(&items[at + 8..at + 8 + key]);
        let value_at = at + 8 + key + 1;
        let Some(value) = read::bytes(items, value_at, value_size as usize) else {
            break;
        };
        entries.push(item_entry(name, value, flags));
        at = value_at + value_size as usize;
    }
    entries
}

fn memchr_end(data: &[u8]) -> Option<usize> {
    memchr::memchr(0, data)
}

fn item_entry(name: String, value: &[u8], flags: u32) -> Entry {
    let is_binary = flags & 0x6 != 0;
    let entry = match text::printable(value).filter(|_| !is_binary) {
        Some(value) => Entry::new("APE", &name, value),
        None => Entry::binary("APE", &name, value.len()),
    };
    match name.to_ascii_lowercase().as_str() {
        "cover art (front)" | "cover art (back)" => entry.with_category(Category::Embedded),
        _ => entry,
    }
}

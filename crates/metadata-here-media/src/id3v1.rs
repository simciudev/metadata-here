//! ID3v1 tags, including the 227-byte "TAG+" extension.

use metadata_here_core::{Category, Entry};

use crate::{read, text};

pub(crate) const TAG_LEN: usize = 128;
pub(crate) const EXTENDED_LEN: usize = 227;

/// Does a 128-byte ID3v1 tag end exactly at `end`?
pub(crate) fn present(data: &[u8], end: usize) -> bool {
    end >= TAG_LEN && read::bytes(data, end - TAG_LEN, 3) == Some(b"TAG")
}

pub(crate) fn entries(data: &[u8], end: usize) -> Vec<Entry> {
    let tag = &data[end - TAG_LEN..end];
    let field = |range: std::ops::Range<usize>| text::latin1(text::until_nul(&tag[range])).trim().to_string();
    let mut entries = Vec::new();
    for (name, value) in
        [("Title", field(3..33)), ("Artist", field(33..63)), ("Album", field(63..93)), ("Year", field(93..97)), ("Comment", field(97..125))]
    {
        if !value.is_empty() {
            entries.push(Entry::new("ID3v1", name, value));
        }
    }
    entries
}

pub(crate) fn numbered_entries(data: &[u8], end: usize) -> Vec<Entry> {
    let mut entries = entries(data, end);
    let tag = &data[end - TAG_LEN..end];
    if tag[125] == 0 && tag[126] != 0 {
        entries.push(Entry::new("ID3v1", "Track number", tag[126].to_string()));
    }
    if tag[127] != 0xFF {
        entries.push(Entry::new("ID3v1", "Genre", tag[127].to_string()).with_category(Category::Other));
    }
    entries
}

pub(crate) fn extended_present(data: &[u8], start: usize) -> bool {
    read::bytes(data, start, 4) == Some(b"TAG+")
}

pub(crate) fn extended_entries(data: &[u8], start: usize) -> Vec<Entry> {
    let ext = &data[start..start + EXTENDED_LEN];
    let field = |range: std::ops::Range<usize>| text::latin1(text::until_nul(&ext[range])).trim().to_string();
    let mut entries = vec![Entry::binary("ID3v1", "Enhanced tag", EXTENDED_LEN).with_category(Category::Embedded)];
    for (name, value) in [("Extended title", field(4..64)), ("Extended artist", field(64..124)), ("Extended album", field(124..184))] {
        if !value.is_empty() {
            entries.push(Entry::new("ID3v1", name, value));
        }
    }
    entries
}

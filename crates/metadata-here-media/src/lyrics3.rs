//! Lyrics3 versions 1 and 2, the tag pair some MP3 rippers append.

use metadata_here_core::{Category, Entry};

use crate::{read, text};

const FOOTER_V2: &[u8; 9] = b"LYRICS200";
const FOOTER_V1: &[u8; 9] = b"LYRICSEND";
const BEGIN: &[u8; 11] = b"LYRICSBEGIN";

pub(crate) fn start_of_tag(data: &[u8], end: usize) -> Option<usize> {
    if end >= 15 && read::bytes(data, end - 9, 9) == Some(&FOOTER_V2[..]) {
        let digits = read::bytes(data, end - 15, 6)?;
        let size: usize = std::str::from_utf8(digits).ok()?.parse().ok()?;
        let start = (end - 15).checked_sub(size)?;
        return (read::bytes(data, start, 11) == Some(&BEGIN[..])).then_some(start);
    }
    if end >= 20 && read::bytes(data, end - 9, 9) == Some(&FOOTER_V1[..]) {
        let earliest = end.saturating_sub(5_100);
        let window = data.get(earliest..end)?;
        return memchr::memmem::rfind(window, BEGIN).map(|at| earliest + at);
    }
    None
}

pub(crate) fn entries(data: &[u8], start: usize, end: usize) -> Vec<Entry> {
    let body = data.get(start..end).unwrap_or_default();
    let mut entries = vec![Entry::binary("Lyrics3", "Lyrics tag", body.len()).with_category(Category::Embedded)];
    let field = |marker: &[u8]| {
        let at = memchr::memmem::find(body, marker)? + marker.len();
        let rest = body.get(at..)?;
        let line_end = rest.iter().position(|&b| b == 0 || b == b'\r' || b == b'\n').unwrap_or(rest.len());
        Some(text::latin1(&rest[..line_end]))
    };
    for (name, marker) in [("Indicated artist", &b"EAR"[..]), ("Indicated album", &b"EAL"[..]), ("Indicated title", &b"ETT"[..])] {
        if let Some(value) = field(marker).filter(|v| !v.trim().is_empty()) {
            entries.push(Entry::new("Lyrics3", name, value));
        }
    }
    entries
}

//! TIFF and DNG: metadata tags are removed from every IFD in place, so all
//! image data offsets stay valid, and the removed values are zeroed.

use std::collections::HashSet;
use std::io::Write;
use std::ops::Range;

use exif::{Context, Tag};
use metadata_here_core::{Entry, Error, FileFormat, FormatHandler, Input, Result, SanitizeOptions, Sanitized};

use crate::exif::{display, is_structural, tag_name};
use crate::ifd::{Ifd, IfdEntry, Tiff};
use crate::{icc, iptc, xmp};

const MAX_IFDS: usize = 4096;
const MAX_SUB_IFD_DEPTH: usize = 4;
const ZEROS: [u8; 8192] = [0; 8192];

const NEW_SUBFILE_TYPE: u16 = 254;
const ORIENTATION: u16 = 274;
const STRIP_OFFSETS: u16 = 273;
const STRIP_BYTE_COUNTS: u16 = 279;
const SUB_IFDS: u16 = 330;
const XMP: u16 = 700;
const JPEG_OFFSETS: u16 = 513;
const JPEG_LENGTHS: u16 = 514;
const IPTC: u16 = 33723;
const PHOTOSHOP: u16 = 34377;
const ICC: u16 = 34675;
const EXIF_IFD: u16 = 34665;
const GPS_IFD: u16 = 34853;
const INTEROP_IFD: u16 = 40965;
const MAKER_NOTE: u16 = 37500;
const DNG_PRIVATE_DATA: u16 = 50740;
const UNIQUE_CAMERA_MODEL: u16 = 50708;
const TEXT_TAGS: [u16; 19] =
    [269, 270, 271, 272, 285, 305, 306, 315, 316, 18246, 18249, 33432, 40091, 40092, 40093, 40094, 40095, 50735, 50827];
const IMAGE_DATA: [(u16, u16); 3] = [(STRIP_OFFSETS, STRIP_BYTE_COUNTS), (325, 326), (JPEG_OFFSETS, JPEG_LENGTHS)];
const SUB_IFD_TAGS: [u16; 3] = [EXIF_IFD, GPS_IFD, INTEROP_IFD];

/// Handles TIFF and DNG files in either byte order, including multi-page files.
pub struct TiffHandler;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Text,
    Orientation,
    Xmp,
    Iptc,
    Photoshop,
    Icc,
    Private,
    ExifIfd,
    GpsIfd,
}

impl Kind {
    fn of(tag: u16) -> Option<Self> {
        Some(match tag {
            ORIENTATION => Kind::Orientation,
            XMP => Kind::Xmp,
            IPTC => Kind::Iptc,
            PHOTOSHOP => Kind::Photoshop,
            ICC => Kind::Icc,
            DNG_PRIVATE_DATA => Kind::Private,
            EXIF_IFD => Kind::ExifIfd,
            GPS_IFD => Kind::GpsIfd,
            _ if TEXT_TAGS.contains(&tag) => Kind::Text,
            _ => return None,
        })
    }

    fn removed(self, options: &SanitizeOptions) -> bool {
        match self {
            Kind::Orientation => !options.keep_orientation,
            Kind::Icc => !options.keep_color_profile,
            _ => true,
        }
    }
}

struct Dirs {
    pages: Vec<Ifd>,
    sub_ifds: Vec<Ifd>,
    removable: Vec<bool>,
}

impl FormatHandler for TiffHandler {
    fn name(&self) -> &'static str {
        "tiff"
    }

    fn formats(&self) -> &'static [FileFormat] {
        &[FileFormat::Tiff]
    }

    fn inspect(&self, input: &Input<'_>) -> Result<Vec<Entry>> {
        let tiff = header(input.bytes)?;
        let dirs = directories(&tiff)?;
        let mut entries: Vec<Entry> = dirs.pages.iter().flat_map(|ifd| &ifd.entries).flat_map(|entry| describe(&tiff, entry)).collect();
        entries.extend(dirs.sub_ifds.iter().flat_map(|ifd| &ifd.entries).flat_map(|entry| describe(&tiff, entry)));
        for (page, removable) in dirs.pages.iter().zip(&dirs.removable) {
            if *removable {
                entries.push(thumbnail_entry(&tiff, page));
            }
        }
        Ok(entries)
    }

    fn sanitize(&self, input: &Input<'_>, out: &mut dyn Write, options: &SanitizeOptions) -> Result<Sanitized> {
        let tiff = header(input.bytes)?;
        let dirs = directories(&tiff)?;
        let nexts = page_nexts(&dirs);

        let mut plan = Plan::default();
        for (index, page) in dirs.pages.iter().enumerate() {
            if dirs.removable[index] {
                plan.remove_page(&tiff, page);
            } else {
                plan.add(&tiff, page, nexts[index], options);
            }
        }
        for ifd in &dirs.sub_ifds {
            plan.add(&tiff, ifd, 0, options);
        }
        let (patches, clipped) = plan.patches()?;
        write_patched(input.bytes, &patches, out)?;

        let mut notes = Vec::new();
        let removed_thumbnails = dirs.removable.iter().filter(|removable| **removable).count();
        if removed_thumbnails > 0 {
            notes.push(format!("Removed {removed_thumbnails} embedded thumbnail page(s) from the TIFF directory chain."));
        }
        if dirs.pages.iter().chain(dirs.sub_ifds.iter()).any(|ifd| ifd.find(UNIQUE_CAMERA_MODEL).is_some()) {
            notes.push("Kept the DNG UniqueCameraModel tag because raw converters need it to pick a camera color profile.".into());
        }
        if clipped {
            notes.push("Some removed TIFF values share bytes with image data or kept tags, so those bytes were left in place; no tag points to them anymore.".into());
        }
        Ok(Sanitized { notes, ..Default::default() })
    }
}

fn malformed(reason: impl std::fmt::Display) -> Error {
    Error::malformed(FileFormat::Tiff, reason)
}

fn header(bytes: &[u8]) -> Result<Tiff<'_>> {
    if matches!(bytes.get(..4), Some(b"II+\0" | b"MM\0+")) {
        return Err(malformed("BigTIFF is not supported"));
    }
    Tiff::new(bytes).ok_or_else(|| malformed("missing TIFF header"))
}

/// The page chain plus the SubIFDs a page points at, each directory read once.
fn directories(tiff: &Tiff<'_>) -> Result<Dirs> {
    let first = tiff.first_ifd().ok_or_else(|| malformed("truncated header"))?;
    let first_ifd = tiff.ifd(first).ok_or_else(|| malformed("the first IFD is unreadable"))?;
    let mut seen = HashSet::from([first]);
    let mut pending = sub_ifd_offsets(tiff, &first_ifd);
    let mut pages = vec![first_ifd];
    while let Some(offset) = pages.last().and_then(|ifd| ifd.next(tiff)) {
        if offset == 0 || !seen.insert(offset) {
            break;
        }
        if pages.len() >= MAX_IFDS {
            return Err(malformed("too many IFDs"));
        }
        let Some(ifd) = tiff.ifd(offset) else { break };
        pending.extend(sub_ifd_offsets(tiff, &ifd));
        pages.push(ifd);
    }
    let removable: Vec<bool> = (0..pages.len()).map(|index| index > 0 && is_thumbnail(tiff, &pages[index])).collect();

    let mut sub_ifds = Vec::new();
    while let Some(offset) = pending.pop() {
        if offset == 0 || !seen.insert(offset) || sub_ifds.len() >= MAX_IFDS {
            continue;
        }
        let Some(ifd) = tiff.ifd(offset) else { continue };
        pending.extend(sub_ifd_offsets(tiff, &ifd));
        sub_ifds.push(ifd);
    }
    Ok(Dirs { pages, sub_ifds, removable })
}

fn sub_ifd_offsets(tiff: &Tiff<'_>, ifd: &Ifd) -> Vec<usize> {
    ifd.find(SUB_IFDS).map(|entry| entry.uints(tiff).map(|offset| offset as usize).collect()).unwrap_or_default()
}

/// A later page is a thumbnail if it declares itself reduced-resolution or holds only JPEG data.
fn is_thumbnail(tiff: &Tiff<'_>, ifd: &Ifd) -> bool {
    let reduced = ifd.find(NEW_SUBFILE_TYPE).and_then(|entry| entry.uint(tiff, 0)).is_some_and(|value| value & 1 != 0);
    reduced || (ifd.find(JPEG_OFFSETS).is_some() && ifd.find(STRIP_OFFSETS).is_none())
}

fn page_nexts(dirs: &Dirs) -> Vec<u32> {
    let kept: Vec<usize> = (0..dirs.pages.len()).filter(|&index| !dirs.removable[index]).collect();
    let mut nexts = vec![0u32; dirs.pages.len()];
    for (position, &index) in kept.iter().enumerate() {
        nexts[index] = kept.get(position + 1).map_or(0, |&next| dirs.pages[next].offset as u32);
    }
    nexts
}

fn thumbnail_entry(tiff: &Tiff<'_>, ifd: &Ifd) -> Entry {
    let length = ifd.find(JPEG_LENGTHS).and_then(|entry| entry.uint(tiff, 0)).unwrap_or_else(|| image_data_len(tiff, ifd));
    Entry::binary("EXIF", "ThumbnailImage", length as usize)
}

fn image_data_len(tiff: &Tiff<'_>, ifd: &Ifd) -> u32 {
    let counts = [STRIP_BYTE_COUNTS, JPEG_LENGTHS].iter().find_map(|tag| ifd.find(*tag));
    counts.map_or(0, |entry| entry.uints(tiff).sum())
}

fn describe(tiff: &Tiff<'_>, entry: &IfdEntry) -> Vec<Entry> {
    if entry.tag == UNIQUE_CAMERA_MODEL {
        return field_entry(tiff, entry, Context::Tiff, "DNG").into_iter().collect();
    }
    let Some(kind) = Kind::of(entry.tag) else { return Vec::new() };
    let bytes = entry.bytes(tiff).unwrap_or_default();
    match kind {
        Kind::Text | Kind::Orientation => field_entry(tiff, entry, Context::Tiff, "EXIF").into_iter().collect(),
        Kind::Xmp => xmp::entries(bytes),
        Kind::Iptc => iptc::iim_entries(bytes),
        Kind::Photoshop => iptc::photoshop_entries(bytes),
        Kind::Icc => vec![icc::entry(bytes)],
        Kind::Private => vec![Entry::binary("MakerNotes", "DNGPrivateData", bytes.len())],
        Kind::ExifIfd => sub_ifd_entries(tiff, entry, Context::Exif, "EXIF"),
        Kind::GpsIfd => sub_ifd_entries(tiff, entry, Context::Gps, "GPS"),
    }
}

fn sub_ifd_entries(tiff: &Tiff<'_>, pointer: &IfdEntry, context: Context, source: &str) -> Vec<Entry> {
    let Some(ifd) = pointer.uint(tiff, 0).and_then(|offset| tiff.ifd(offset as usize)) else { return Vec::new() };
    ifd.entries
        .iter()
        .filter_map(|entry| {
            if context == Context::Exif && entry.tag == MAKER_NOTE {
                return Some(Entry::binary("MakerNotes", "MakerNote", entry.bytes(tiff).map_or(0, <[u8]>::len)));
            }
            if is_structural(Tag(context, entry.tag)) {
                return None;
            }
            field_entry(tiff, entry, context, source)
        })
        .collect()
}

fn field_entry(tiff: &Tiff<'_>, entry: &IfdEntry, context: Context, source: &str) -> Option<Entry> {
    let tag = Tag(context, entry.tag);
    Some(Entry::new(source, tag_name(tag), display(tag, entry.value(tiff)?, tiff.is_little_endian())))
}

enum Patch {
    Write(Range<usize>, Vec<u8>),
    Zero(Range<usize>),
}

impl Patch {
    fn range(&self) -> &Range<usize> {
        match self {
            Patch::Write(range, _) | Patch::Zero(range) => range,
        }
    }
}

/// Collects table rewrites, bytes to zero, and bytes that must never change.
#[derive(Default)]
struct Plan {
    rewrites: Vec<(Range<usize>, Vec<u8>)>,
    zeros: Vec<Range<usize>>,
    tables: Vec<Range<usize>>,
    data: Vec<Range<usize>>,
}

impl Plan {
    fn add(&mut self, tiff: &Tiff<'_>, ifd: &Ifd, next: u32, options: &SanitizeOptions) {
        let (removed, kept): (Vec<&IfdEntry>, Vec<&IfdEntry>) =
            ifd.entries.iter().partition(|entry| Kind::of(entry.tag).is_some_and(|kind| kind.removed(options)));
        self.tables.push(ifd.range());
        self.data.extend(kept.iter().filter(|entry| !entry.is_inline()).filter_map(|entry| entry.value_range(tiff)));
        self.data.extend(image_data_ranges(tiff, ifd));
        if removed.is_empty() && next == ifd.next(tiff).unwrap_or(0) as u32 {
            return;
        }
        self.rewrites.push((ifd.range(), table(tiff, ifd, &kept, next)));
        for entry in removed {
            self.zero(tiff, entry, 0);
        }
    }

    /// Drops a thumbnail page: its table, its values and its image data are all zeroed.
    fn remove_page(&mut self, tiff: &Tiff<'_>, ifd: &Ifd) {
        self.zeros.push(ifd.range());
        self.zeros.extend(image_data_ranges(tiff, ifd));
        for entry in &ifd.entries {
            self.zero(tiff, entry, 0);
        }
    }

    fn zero(&mut self, tiff: &Tiff<'_>, entry: &IfdEntry, depth: usize) {
        if !entry.is_inline() {
            self.zeros.extend(entry.value_range(tiff));
        }
        if depth >= MAX_SUB_IFD_DEPTH || !SUB_IFD_TAGS.contains(&entry.tag) {
            return;
        }
        let Some(sub) = entry.uint(tiff, 0).and_then(|offset| tiff.ifd(offset as usize)) else { return };
        self.zeros.push(sub.range());
        self.zeros.extend(image_data_ranges(tiff, &sub));
        for child in &sub.entries {
            self.zero(tiff, child, depth + 1);
        }
    }

    /// Orders the edits and reports whether some bytes could not be zeroed.
    fn patches(self) -> Result<(Vec<Patch>, bool)> {
        if self.rewrites.iter().any(|(table, _)| self.data.iter().any(|data| table.start < data.end && data.start < table.end)) {
            return Err(malformed("an IFD overlaps image data"));
        }
        let mut protected = self.tables;
        protected.extend(self.data);
        protected.push(0..8);
        let (zeros, clipped) = subtract(merge(self.zeros), &merge(protected));

        let mut patches: Vec<Patch> = self.rewrites.into_iter().map(|(range, bytes)| Patch::Write(range, bytes)).collect();
        patches.extend(zeros.into_iter().map(Patch::Zero));
        patches.sort_by_key(|patch| patch.range().start);
        if patches.windows(2).any(|pair| pair[0].range().end > pair[1].range().start) {
            return Err(malformed("IFDs overlap each other"));
        }
        Ok((patches, clipped))
    }
}

fn image_data_ranges(tiff: &Tiff<'_>, ifd: &Ifd) -> Vec<Range<usize>> {
    let end_of_file = tiff.bytes.len();
    IMAGE_DATA
        .iter()
        .filter_map(|(offsets_tag, counts_tag)| Some((ifd.find(*offsets_tag)?, ifd.find(*counts_tag)?)))
        .flat_map(|(offsets, counts)| {
            offsets
                .uints(tiff)
                .zip(counts.uints(tiff))
                .map(|(start, length)| {
                    let start = (start as usize).min(end_of_file);
                    start..start.saturating_add(length as usize).min(end_of_file)
                })
                .collect::<Vec<_>>()
        })
        .filter(|range| range.start < range.end)
        .collect()
}

/// The IFD table without the removed entries, padded to its old size.
fn table(tiff: &Tiff<'_>, ifd: &Ifd, kept: &[&IfdEntry], next: u32) -> Vec<u8> {
    let range = ifd.range();
    let mut table = Vec::with_capacity(range.len());
    table.extend_from_slice(&tiff.u16_bytes(kept.len() as u16));
    for entry in kept {
        table.extend_from_slice(&tiff.bytes[entry.position..entry.position + 12]);
    }
    table.extend_from_slice(&tiff.u32_bytes(next));
    table.resize(range.len(), 0);
    table
}

fn merge(mut ranges: Vec<Range<usize>>) -> Vec<Range<usize>> {
    ranges.retain(|range| range.start < range.end);
    ranges.sort_by_key(|range| range.start);
    let mut merged: Vec<Range<usize>> = Vec::with_capacity(ranges.len());
    for range in ranges {
        match merged.last_mut() {
            Some(last) if range.start <= last.end => last.end = last.end.max(range.end),
            _ => merged.push(range),
        }
    }
    merged
}

fn subtract(zeros: Vec<Range<usize>>, protected: &[Range<usize>]) -> (Vec<Range<usize>>, bool) {
    let mut result = Vec::with_capacity(zeros.len());
    let mut clipped = false;
    for zero in zeros {
        let mut cursor = zero.start;
        let first = protected.partition_point(|guard| guard.end <= zero.start);
        for guard in protected[first..].iter().take_while(|guard| guard.start < zero.end) {
            clipped = true;
            if guard.start > cursor {
                result.push(cursor..guard.start);
            }
            cursor = cursor.max(guard.end);
        }
        if cursor < zero.end {
            result.push(cursor..zero.end);
        }
    }
    (result, clipped)
}

fn write_patched(bytes: &[u8], patches: &[Patch], out: &mut dyn Write) -> Result<()> {
    let mut position = 0;
    for patch in patches {
        out.write_all(&bytes[position..patch.range().start])?;
        match patch {
            Patch::Write(_, replacement) => out.write_all(replacement)?,
            Patch::Zero(range) => {
                let mut left = range.len();
                while left > 0 {
                    let chunk = left.min(ZEROS.len());
                    out.write_all(&ZEROS[..chunk])?;
                    left -= chunk;
                }
            }
        }
        position = patch.range().end;
    }
    out.write_all(&bytes[position..])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::{self, keys};
    use metadata_here_core::Category;

    fn entries(bytes: &[u8]) -> Vec<Entry> {
        fixtures::inspect(&TiffHandler, bytes, FileFormat::Tiff)
    }

    fn pages(bytes: &[u8]) -> usize {
        let tiff = Tiff::new(bytes).expect("valid tiff");
        let mut pages = 0;
        let mut offset = tiff.first_ifd().unwrap_or(0);
        while offset != 0 {
            let Some(ifd) = tiff.ifd(offset) else { break };
            pages += 1;
            offset = ifd.next(&tiff).unwrap_or(0);
        }
        pages
    }

    #[test]
    fn detects_every_metadata_tag_in_both_byte_orders() {
        for little_endian in [true, false] {
            let original = fixtures::tiff_bytes(little_endian, 6, true);
            let found = entries(&original);
            for (key, category) in [
                ("EXIF:Make", Category::Device),
                ("EXIF:Software", Category::Software),
                ("EXIF:Artist", Category::Author),
                ("EXIF:DateTime", Category::Time),
                ("EXIF:Orientation", Category::Orientation),
                ("GPS:GPSLatitude", Category::Location),
                ("XMP-xmp:CreatorTool", Category::Software),
                ("IPTC:By-line", Category::Author),
                ("ICC:ProfileDescription", Category::ColorProfile),
                ("MakerNotes:MakerNote", Category::Device),
                ("EXIF:ThumbnailImage", Category::Thumbnail),
            ] {
                let entry = found.iter().find(|entry| entry.key() == key).unwrap_or_else(|| panic!("missing {key} in {:?}", keys(&found)));
                assert_eq!(entry.category, category, "{key}");
            }
        }
    }

    #[test]
    fn removes_metadata_tags_and_the_thumbnail_page() {
        for little_endian in [true, false] {
            let original = fixtures::tiff_bytes(little_endian, 6, true);
            let (cleaned, sanitized) = fixtures::clean(&TiffHandler, &original, FileFormat::Tiff, &SanitizeOptions::default());
            assert_eq!(keys(&entries(&cleaned)), ["EXIF:Orientation"]);
            assert_eq!(pages(&cleaned), 1);
            assert!(sanitized.notes.iter().any(|note| note.contains("thumbnail page")));
            for secret in ["Canon EOS R5", "Ada Lovelace", "thumb-nail", "Lightroom", "Holiday"] {
                assert!(memchr::memmem::find(&cleaned, secret.as_bytes()).is_none(), "{secret} survived");
            }
            assert_eq!(cleaned.len(), original.len());
            fixtures::assert_same_pixels(&original, &cleaned);
        }
    }

    #[test]
    fn orientation_and_color_profile_options_are_respected() {
        let original = fixtures::tiff_bytes(false, 8, true);
        let options = SanitizeOptions { keep_color_profile: true, keep_orientation: false };
        let (cleaned, _) = fixtures::clean(&TiffHandler, &original, FileFormat::Tiff, &options);
        assert_eq!(keys(&entries(&cleaned)), ["ICC:ProfileDescription"]);
        fixtures::assert_same_pixels(&original, &cleaned);
    }

    #[test]
    fn every_page_of_a_multipage_file_survives() {
        for little_endian in [true, false] {
            let original = fixtures::tiff_multipage(little_endian);
            assert_eq!(pages(&original), 2);
            let (cleaned, _) = fixtures::clean(&TiffHandler, &original, FileFormat::Tiff, &SanitizeOptions::default());
            assert_eq!(pages(&cleaned), 2);
            assert!(entries(&cleaned).iter().all(|entry| entry.category == Category::Orientation));
            assert!(memchr::memmem::find(&cleaned, b"Ada Lovelace").is_none());
            assert_eq!(cleaned.len(), original.len());
            fixtures::assert_same_pixels(&original, &cleaned);
        }
    }

    #[test]
    fn malformed_input_is_reported_not_panicked() {
        for bytes in [b"II+\0".to_vec(), b"MM\0*\x00\x00".to_vec(), b"MM\0*\x00\x00\x00\x08\x00\x09\x01".to_vec(), b"nonsense".to_vec()] {
            let tools = metadata_here_core::ExternalTools::none();
            let input = Input { bytes: &bytes, path: std::path::Path::new("broken.tif"), format: FileFormat::Tiff, tools: &tools };
            assert!(matches!(TiffHandler.inspect(&input), Err(Error::Malformed { .. })), "{bytes:?}");
        }
    }
}

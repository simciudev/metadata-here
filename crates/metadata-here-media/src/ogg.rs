//! Ogg: rebuilds the comment header of the first Vorbis or Opus stream.
//!
//! The comment packet becomes an empty comment list and the header pages are
//! re-paginated with correct lacing, sequence numbers and CRCs. Pages after the
//! header are copied byte for byte, and only renumbered when the header pages
//! changed count.

use std::io::Write;
use std::ops::Range;

use metadata_here_core::{Entry, Error, FileFormat, FormatHandler, Input, Result, SanitizeOptions, Sanitized};

use crate::{read, vorbis};

const CONTINUED: u8 = 0x01;
const BEGINNING: u8 = 0x02;
const VORBIS_IDENT: &[u8] = b"\x01vorbis";
const VORBIS_COMMENT: &[u8] = b"\x03vorbis";
const OPUS_IDENT: &[u8] = b"OpusHead";
const OPUS_COMMENT: &[u8] = b"OpusTags";
const MAX_LACE_PER_PAGE: usize = 255;

pub struct OggHandler;

impl FormatHandler for OggHandler {
    fn name(&self) -> &'static str {
        "ogg"
    }

    fn formats(&self) -> &'static [FileFormat] {
        &[FileFormat::Ogg]
    }

    fn inspect(&self, input: &Input<'_>) -> Result<Vec<Entry>> {
        Ok(analysis(input.bytes, input.format)?.entries())
    }

    fn sanitize(&self, input: &Input<'_>, out: &mut dyn Write, _: &SanitizeOptions) -> Result<Sanitized> {
        let found = analysis(input.bytes, input.format)?;
        let Some(first) = found.streams.first() else {
            out.write_all(input.bytes)?;
            return Ok(Sanitized {
                notes: vec!["No Vorbis or Opus stream header was found, so nothing was removed.".into()],
                ..Default::default()
            });
        };
        let mut notes = Vec::new();
        let extra = found.streams.len().saturating_sub(1);
        if extra > 0 {
            notes.push(format!(
                "{extra} further logical stream{} keep their comments: only the first stream is rewritten.",
                if extra == 1 { "" } else { "s" }
            ));
        }
        let pages = &found.pages;
        if first.pages.len() < 2 {
            out.write_all(input.bytes)?;
            notes.push("The comment header shares a page with the identification header, so it was kept.".into());
            return Ok(Sanitized { notes, ..Default::default() });
        }

        let rewritten = first.pages.start + 1..first.pages.end;
        out.write_all(&input.bytes[..pages[first.pages.start].len])?;
        let comment = empty_comment(first.codec);
        let mut packets: Vec<&[u8]> = vec![&comment];
        packets.extend(first.extra.iter().map(Vec::as_slice));
        let (header, page_count) = paginate(first.serial, pages[rewritten.start].seq, &packets);
        out.write_all(&header)?;

        let delta = page_count as i64 - rewritten.len() as i64;
        for page in &pages[rewritten.end..] {
            let bytes = read::bytes(input.bytes, page.offset, page.len).unwrap_or_default();
            if page.serial == first.serial && delta != 0 {
                out.write_all(&renumbered(bytes, page.seq, delta)?)?;
            } else {
                out.write_all(bytes)?;
            }
        }
        Ok(Sanitized { notes, ..Default::default() })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Codec {
    Vorbis,
    Opus,
}

impl Codec {
    fn identify(packet: &[u8]) -> Option<Self> {
        if packet.starts_with(VORBIS_IDENT) {
            Some(Codec::Vorbis)
        } else if packet.starts_with(OPUS_IDENT) {
            Some(Codec::Opus)
        } else {
            None
        }
    }

    fn source(self) -> &'static str {
        match self {
            Codec::Vorbis => "Vorbis",
            Codec::Opus => "Opus",
        }
    }

    fn comment_signature(self) -> &'static [u8] {
        match self {
            Codec::Vorbis => VORBIS_COMMENT,
            Codec::Opus => OPUS_COMMENT,
        }
    }

    fn header_packets(self) -> usize {
        match self {
            Codec::Vorbis => 3,
            Codec::Opus => 2,
        }
    }
}

struct Page<'a> {
    offset: usize,
    len: usize,
    header_type: u8,
    serial: u32,
    seq: u32,
    granule: u64,
    lace: &'a [u8],
    payload: &'a [u8],
}

struct Stream {
    serial: u32,
    codec: Codec,
    comments: vorbis::Comments,
    extra: Vec<Vec<u8>>,
    pages: Range<usize>,
}

struct Analysis<'a> {
    pages: Vec<Page<'a>>,
    streams: Vec<Stream>,
}

impl Analysis<'_> {
    fn entries(&self) -> Vec<Entry> {
        self.streams.iter().flat_map(|stream| stream.comments.entries(stream.codec.source())).collect()
    }
}

fn analysis(data: &[u8], format: FileFormat) -> Result<Analysis<'_>> {
    let pages = parse_pages(data, format)?;
    let mut streams = Vec::new();
    for (index, page) in pages.iter().enumerate() {
        if page.header_type & BEGINNING == 0 {
            continue;
        }
        if let Some(stream) = stream_header(&pages, index) {
            streams.push(stream);
        }
    }
    Ok(Analysis { pages, streams })
}

fn parse_pages(data: &[u8], format: FileFormat) -> Result<Vec<Page<'_>>> {
    let mut pages = Vec::new();
    let mut at = 0;
    while at < data.len() {
        let header = read::bytes(data, at, 27).ok_or_else(|| Error::malformed(format, "an Ogg page header is cut short"))?;
        if &header[..4] != b"OggS" {
            return Err(Error::malformed(format, format!("no Ogg page at byte {at}")));
        }
        let segments = header[26] as usize;
        let lace = read::bytes(data, at + 27, segments).ok_or_else(|| Error::malformed(format, "an Ogg lacing table is cut short"))?;
        let payload_len: usize = lace.iter().map(|&n| usize::from(n)).sum();
        let payload = read::bytes(data, at + 27 + segments, payload_len)
            .ok_or_else(|| Error::malformed(format, "an Ogg page payload is cut short"))?;
        let len = 27 + segments + payload_len;
        pages.push(Page {
            offset: at,
            len,
            header_type: header[5],
            serial: read::u32_le(header, 14).unwrap_or_default(),
            seq: read::u32_le(header, 18).unwrap_or_default(),
            granule: read::u64_le(header, 6).unwrap_or_default(),
            lace,
            payload,
        });
        at += len;
    }
    Ok(pages)
}

fn stream_header(pages: &[Page<'_>], start: usize) -> Option<Stream> {
    let serial = pages[start].serial;
    let mut packets: Vec<Vec<u8>> = Vec::new();
    let mut current = Vec::new();
    let mut last_page;
    let mut codec = None;

    for (index, page) in pages.iter().enumerate().skip(start) {
        if page.serial != serial || page.granule != 0 {
            continue;
        }
        let mut payload = page.payload;
        for &lace in page.lace {
            let (chunk, rest) = payload.split_at(usize::from(lace).min(payload.len()));
            current.extend_from_slice(chunk);
            payload = rest;
            if lace < 255 {
                if codec.is_none() {
                    codec = Codec::identify(&current);
                    codec?;
                }
                packets.push(std::mem::take(&mut current));
                last_page = index;
                if packets.len() == codec?.header_packets() {
                    let signature = codec?.comment_signature();
                    let comment = packets.get(1)?.strip_prefix(signature)?;
                    let comments = vorbis::parse(comment)?;
                    let extra = packets.iter().skip(2).cloned().collect();
                    return Some(Stream { serial, codec: codec?, comments, extra, pages: start..last_page + 1 });
                }
            }
        }
        if index - start > 64 {
            return None;
        }
    }
    None
}

fn empty_comment(codec: Codec) -> Vec<u8> {
    let mut packet = codec.comment_signature().to_vec();
    packet.extend_from_slice(&vorbis::empty());
    if codec == Codec::Vorbis {
        packet.push(0x01);
    }
    packet
}

/// Builds the header pages for `packets`, returning them and how many there are.
fn paginate(serial: u32, first_seq: u32, packets: &[&[u8]]) -> (Vec<u8>, usize) {
    let mut lace = Vec::new();
    for packet in packets {
        let mut remaining = packet.len();
        while remaining >= 255 {
            lace.push(255);
            remaining -= 255;
        }
        lace.push(remaining as u8);
    }
    let payload: Vec<u8> = packets.concat();

    let mut out = Vec::new();
    let mut payload_at = 0;
    let mut continued = false;
    for (index, table) in lace.chunks(MAX_LACE_PER_PAGE).enumerate() {
        let len: usize = table.iter().map(|&n| usize::from(n)).sum();
        let header_type = if continued { CONTINUED } else { 0 };
        write_page(&mut out, serial, first_seq + index as u32, header_type, 0, table, &payload[payload_at..payload_at + len]);
        payload_at += len;
        continued = table.last() == Some(&255);
    }
    (out, lace.len().div_ceil(MAX_LACE_PER_PAGE).max(1))
}

fn write_page(out: &mut Vec<u8>, serial: u32, seq: u32, header_type: u8, granule: u64, lace: &[u8], payload: &[u8]) {
    let start = out.len();
    out.extend_from_slice(b"OggS");
    out.push(0);
    out.push(header_type);
    out.extend_from_slice(&granule.to_le_bytes());
    out.extend_from_slice(&serial.to_le_bytes());
    out.extend_from_slice(&seq.to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.push(lace.len() as u8);
    out.extend_from_slice(lace);
    out.extend_from_slice(payload);
    let crc = crc32(&out[start..]);
    out[start + 22..start + 26].copy_from_slice(&crc.to_le_bytes());
}

fn renumbered(page: &[u8], seq: u32, delta: i64) -> Result<Vec<u8>> {
    let mut patched = page.to_vec();
    if patched.len() < 27 {
        return Err(Error::malformed(FileFormat::Ogg, "an Ogg page header is cut short"));
    }
    let seq = (seq as i64 + delta).clamp(0, i64::from(u32::MAX)) as u32;
    patched[18..22].copy_from_slice(&seq.to_le_bytes());
    patched[22..26].fill(0);
    let crc = crc32(&patched);
    patched[22..26].copy_from_slice(&crc.to_le_bytes());
    Ok(patched)
}

const fn crc_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut index = 0;
    while index < 256 {
        let mut value = (index as u32) << 24;
        let mut bit = 0;
        while bit < 8 {
            value = if value & 0x8000_0000 != 0 { value << 1 ^ 0x04C1_1DB7 } else { value << 1 };
            bit += 1;
        }
        table[index] = value;
        index += 1;
    }
    table
}

static CRC_TABLE: [u32; 256] = crc_table();

/// The Ogg CRC-32: polynomial 0x04C11DB7, no reflection and no final inversion.
pub(crate) fn crc32(data: &[u8]) -> u32 {
    data.iter().fold(0u32, |crc, &byte| (crc << 8) ^ CRC_TABLE[((crc >> 24) as u8 ^ byte) as usize])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checksums_known_pages() {
        assert_eq!(crc32(b""), 0);
        assert_eq!(crc32(b"123456789"), 0x89A1_897F);
    }
}

#![allow(dead_code)]

//! Builders for small but valid media files, used by the crate's tests.

use std::path::Path;
use std::sync::Arc;

use metadata_here_core::{Entry, ExternalTools, FileFormat, FormatHandler, Input, SanitizeOptions, Sanitized};

pub fn handler(format: FileFormat) -> Arc<dyn FormatHandler> {
    metadata_here_media::handlers().into_iter().find(|handler| handler.formats().contains(&format)).expect("a handler for the format")
}

pub fn inspect(bytes: &[u8], format: FileFormat) -> Vec<Entry> {
    handler(format).inspect(&input(bytes, format, &ExternalTools::none())).expect("inspect succeeds")
}

pub fn inspect_with(bytes: &[u8], format: FileFormat, tools: &ExternalTools) -> Vec<Entry> {
    handler(format).inspect(&input(bytes, format, tools)).expect("inspect succeeds")
}

pub fn sanitize(bytes: &[u8], format: FileFormat) -> Vec<u8> {
    sanitize_with(bytes, format, &ExternalTools::none()).0
}

pub fn sanitize_with(bytes: &[u8], format: FileFormat, tools: &ExternalTools) -> (Vec<u8>, Sanitized) {
    let mut out = Vec::new();
    let sanitized =
        handler(format).sanitize(&input(bytes, format, tools), &mut out, &SanitizeOptions::default()).expect("sanitize succeeds");
    (out, sanitized)
}

fn input<'a>(bytes: &'a [u8], format: FileFormat, tools: &'a ExternalTools) -> Input<'a> {
    Input { bytes, path: Path::new("fixture.bin"), format, tools }
}

pub fn try_sanitize(bytes: &[u8], format: FileFormat) -> metadata_here_core::Result<Vec<u8>> {
    let mut out = Vec::new();
    handler(format).sanitize(&input(bytes, format, &ExternalTools::none()), &mut out, &SanitizeOptions::default())?;
    Ok(out)
}

pub fn flac_blocks(file: &[u8]) -> Vec<(u8, Vec<u8>)> {
    let mut blocks = Vec::new();
    let mut at = 4;
    loop {
        let kind = file[at] & 0x7F;
        let len = usize::from(file[at + 1]) << 16 | usize::from(file[at + 2]) << 8 | usize::from(file[at + 3]);
        blocks.push((kind, file[at + 4..at + 4 + len].to_vec()));
        at += 4 + len;
        if file[at - 4 - len] & 0x80 != 0 || at >= file.len() {
            break;
        }
    }
    blocks
}

pub fn flac_last_block_flag(file: &[u8]) -> bool {
    let mut at = 4;
    loop {
        let len = usize::from(file[at + 1]) << 16 | usize::from(file[at + 2]) << 8 | usize::from(file[at + 3]);
        let last = file[at] & 0x80 != 0;
        at += 4 + len;
        if last {
            return true;
        }
        if at >= file.len() {
            return false;
        }
    }
}

pub fn names(entries: &[Entry]) -> Vec<String> {
    entries.iter().map(|entry| entry.name.clone()).collect()
}

pub fn has(entries: &[Entry], name: &str) -> bool {
    entries.iter().any(|entry| entry.name == name)
}

pub fn tools_with_ffmpeg(path: std::path::PathBuf) -> ExternalTools {
    ExternalTools { exiftool: None, ffmpeg: Some(path) }
}

pub fn syncsafe(size: usize) -> [u8; 4] {
    let bytes = size as u32;
    [(bytes >> 21) as u8 & 0x7F, (bytes >> 14) as u8 & 0x7F, (bytes >> 7) as u8 & 0x7F, bytes as u8 & 0x7F]
}

pub fn utf16_bom(text: &str) -> Vec<u8> {
    let mut bytes = vec![0xFF, 0xFE];
    for unit in text.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    bytes
}

// ---------------------------------------------------------------- MP3

pub fn mp3_audio() -> Vec<u8> {
    let mut audio = Vec::new();
    for _ in 0..6 {
        let mut frame = vec![0xFF, 0xFB, 0x90, 0x00];
        frame.extend(std::iter::repeat_n(0x5A, 413));
        audio.extend(frame);
    }
    audio
}

fn id3_frame(id: &[u8], body: &[u8]) -> Vec<u8> {
    let mut frame = id.to_vec();
    frame.extend_from_slice(&(body.len() as u32).to_be_bytes());
    frame.extend_from_slice(&[0, 0]);
    frame.extend_from_slice(body);
    frame
}

pub fn unsynchronise(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    for (index, &byte) in data.iter().enumerate() {
        out.push(byte);
        let next = data.get(index + 1).copied().unwrap_or_default();
        if byte == 0xFF && (next == 0 || next >= 0xE0) {
            out.push(0);
        }
    }
    out
}

pub fn id3v2(frames: &[Vec<u8>], padding: usize) -> Vec<u8> {
    let size: usize = frames.iter().map(Vec::len).sum::<usize>() + padding;
    let mut tag = b"ID3".to_vec();
    tag.extend_from_slice(&[3, 0, 0]);
    tag.extend_from_slice(&syncsafe(size));
    for frame in frames {
        tag.extend_from_slice(frame);
    }
    tag.extend(std::iter::repeat_n(0, padding));
    tag
}

pub fn id3_metadata_frames() -> Vec<Vec<u8>> {
    let mut comment = vec![1u8];
    comment.extend_from_slice(b"eng");
    comment.extend(utf16_bom("note"));
    comment.extend_from_slice(&[0, 0]);
    comment.extend(utf16_bom("Recorded at home"));

    let mut picture = vec![0u8];
    picture.extend_from_slice(b"image/jpeg\0");
    picture.push(3);
    picture.push(0);
    picture.extend(std::iter::repeat_n(0x42, 32));

    let mut user_text = vec![3u8];
    user_text.extend_from_slice(b"location\0");
    user_text.extend_from_slice(b"52.2297,21.0122");

    vec![
        id3_frame(b"TIT2", &[&[3u8][..], b"Secret Title"].concat()),
        id3_frame(b"TPE1", &[&[1u8][..], &utf16_bom("Ada Lovelace")].concat()),
        id3_frame(b"TALB", &[&[3u8][..], b"Album"].concat()),
        id3_frame(b"TDRC", &[&[3u8][..], b"2021-05-04"].concat()),
        id3_frame(b"TSSE", &[&[3u8][..], b"LAME 3.100"].concat()),
        id3_frame(b"COMM", &comment),
        id3_frame(b"APIC", &picture),
        id3_frame(b"TXXX", &user_text),
    ]
}

pub fn id3v1() -> Vec<u8> {
    let mut tag = b"TAG".to_vec();
    let field = |text: &str, len: usize| {
        let mut bytes = text.as_bytes().to_vec();
        bytes.resize(len, 0);
        bytes
    };
    tag.extend(field("Old Title", 30));
    tag.extend(field("Old Artist", 30));
    tag.extend(field("Old Album", 30));
    tag.extend(field("1999", 4));
    tag.extend(field("Old comment", 28));
    tag.extend_from_slice(&[0, 7]);
    tag.push(17);
    tag
}

pub fn ape_tag() -> Vec<u8> {
    let mut items = Vec::new();
    for (key, value) in [("Artist", "APE Artist"), ("Album", "APE Album")] {
        items.extend_from_slice(&(value.len() as u32).to_le_bytes());
        items.extend_from_slice(&0u32.to_le_bytes());
        items.extend_from_slice(key.as_bytes());
        items.push(0);
        items.extend_from_slice(value.as_bytes());
    }
    let size = (items.len() + 32) as u32;
    let mut tag = items;
    tag.extend_from_slice(b"APETAGEX");
    tag.extend_from_slice(&2000u32.to_le_bytes());
    tag.extend_from_slice(&size.to_le_bytes());
    tag.extend_from_slice(&2u32.to_le_bytes());
    tag.extend_from_slice(&0u32.to_le_bytes());
    tag.extend_from_slice(&[0; 8]);
    tag
}

pub fn mp3() -> Vec<u8> {
    let mut file = id3v2(&id3_metadata_frames(), 64);
    file.extend(mp3_audio());
    file.extend(ape_tag());
    file.extend(id3v1());
    file
}

// ---------------------------------------------------------------- FLAC

pub fn flac_block(kind: u8, body: &[u8], last: bool) -> Vec<u8> {
    let mut block = vec![kind | if last { 0x80 } else { 0 }];
    block.extend_from_slice(&(body.len() as u32).to_be_bytes()[1..]);
    block.extend_from_slice(body);
    block
}

pub fn flac_streaminfo() -> Vec<u8> {
    let mut info = vec![0u8; 34];
    info[0..2].copy_from_slice(&4096u16.to_be_bytes());
    info[2..4].copy_from_slice(&4096u16.to_be_bytes());
    info[10..18].copy_from_slice(&(44_100u64 << 44 | 4_410u64 << 24).to_be_bytes());
    info
}

pub fn vorbis_comment(vendor: &str, fields: &[(&str, &str)]) -> Vec<u8> {
    let mut body = (vendor.len() as u32).to_le_bytes().to_vec();
    body.extend_from_slice(vendor.as_bytes());
    body.extend_from_slice(&(fields.len() as u32).to_le_bytes());
    for (name, value) in fields {
        let field = format!("{name}={value}");
        body.extend_from_slice(&(field.len() as u32).to_le_bytes());
        body.extend_from_slice(field.as_bytes());
    }
    body
}

pub fn flac_picture() -> Vec<u8> {
    let mut picture = Vec::new();
    picture.extend_from_slice(&3u32.to_be_bytes());
    picture.extend_from_slice(&10u32.to_be_bytes());
    picture.extend_from_slice(b"image/jpeg");
    picture.extend_from_slice(&0u32.to_be_bytes());
    picture.extend_from_slice(&1u32.to_be_bytes());
    picture.extend_from_slice(&1u32.to_be_bytes());
    picture.extend_from_slice(&24u32.to_be_bytes());
    picture.extend_from_slice(&0u32.to_be_bytes());
    picture.extend_from_slice(&4u32.to_be_bytes());
    picture.extend_from_slice(&[0x42; 16]);
    picture
}

pub fn flac_audio() -> Vec<u8> {
    let mut audio = vec![0xFF, 0xF8, 0x69, 0x18];
    audio.extend(std::iter::repeat_n(0x33, 200));
    audio
}

pub fn flac() -> Vec<u8> {
    let mut file = b"fLaC".to_vec();
    file.extend(flac_block(0, &flac_streaminfo(), false));
    file.extend(flac_block(3, &[0u8; 18], false));
    file.extend(flac_block(
        4,
        &vorbis_comment("reference libFLAC 1.4.3", &[("TITLE", "Secret"), ("ARTIST", "Ada"), ("ENCODER", "flac")]),
        false,
    ));
    file.extend(flac_block(6, &flac_picture(), false));
    file.extend(flac_block(2, b"TESTapp", false));
    file.extend(flac_block(1, &[0u8; 128], true));
    file.extend(flac_audio());
    file
}

// ---------------------------------------------------------------- Ogg

pub const OGG_CRC_TABLE: [u32; 256] = {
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
};

pub fn ogg_crc(data: &[u8]) -> u32 {
    data.iter().fold(0u32, |crc, &byte| (crc << 8) ^ OGG_CRC_TABLE[((crc >> 24) as u8 ^ byte) as usize])
}

pub fn ogg_page(serial: u32, seq: u32, header_type: u8, granule: u64, packets: &[&[u8]]) -> Vec<u8> {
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
    let mut page = b"OggS".to_vec();
    page.push(0);
    page.push(header_type);
    page.extend_from_slice(&granule.to_le_bytes());
    page.extend_from_slice(&serial.to_le_bytes());
    page.extend_from_slice(&seq.to_le_bytes());
    page.extend_from_slice(&[0; 4]);
    page.push(lace.len() as u8);
    page.extend_from_slice(&lace);
    page.extend_from_slice(&payload);
    let crc = ogg_crc(&page);
    page[22..26].copy_from_slice(&crc.to_le_bytes());
    page
}

pub struct OggPages {
    pub pages: Vec<Vec<u8>>,
    pub serials: Vec<u32>,
}

pub fn ogg_pages(file: &[u8]) -> OggPages {
    let mut pages = Vec::new();
    let mut serials = Vec::new();
    let mut at = 0;
    while at + 27 <= file.len() {
        let segments = file[at + 26] as usize;
        let lace = &file[at + 27..at + 27 + segments];
        let payload: usize = lace.iter().map(|&n| usize::from(n)).sum();
        let len = 27 + segments + payload;
        serials.push(u32::from_le_bytes(file[at + 14..at + 18].try_into().unwrap()));
        pages.push(file[at..at + len].to_vec());
        at += len;
    }
    OggPages { pages, serials }
}

pub fn ogg_page_crc_ok(page: &[u8]) -> bool {
    let mut copy = page.to_vec();
    let stored = u32::from_le_bytes(copy[22..26].try_into().unwrap());
    copy[22..26].fill(0);
    ogg_crc(&copy) == stored
}

pub fn ogg_page_payloads(page: &[u8]) -> Vec<Vec<u8>> {
    let segments = page[26] as usize;
    let lace = &page[27..27 + segments];
    let mut payloads = Vec::new();
    let mut at = 27 + segments;
    let mut current = Vec::new();
    for &value in lace {
        current.extend_from_slice(&page[at..at + usize::from(value)]);
        at += usize::from(value);
        if value < 255 {
            payloads.push(std::mem::take(&mut current));
        }
    }
    payloads
}

pub const VORBIS_SERIAL: u32 = 0x1234_5678;
pub const OPUS_SERIAL: u32 = 0x0BADCAFE;

pub fn vorbis_ident() -> Vec<u8> {
    let mut packet = b"\x01vorbis".to_vec();
    packet.extend_from_slice(&0u32.to_le_bytes());
    packet.push(2);
    packet.extend_from_slice(&44_100u32.to_le_bytes());
    packet.extend_from_slice(&0i32.to_le_bytes());
    packet.extend_from_slice(&128_000i32.to_le_bytes());
    packet.extend_from_slice(&0i32.to_le_bytes());
    packet.push(0xB8);
    packet.push(0x01);
    packet
}

pub fn vorbis_comment_packet() -> Vec<u8> {
    let mut packet = b"\x03vorbis".to_vec();
    packet.extend(vorbis_comment(
        "Xiph.Org libVorbis I 20200704",
        &[("ARTIST", "Ada"), ("TITLE", "Secret"), ("METADATA_BLOCK_PICTURE", "AAAA")],
    ));
    packet.push(0x01);
    packet
}

pub fn vorbis_setup() -> Vec<u8> {
    let mut packet = b"\x05vorbis".to_vec();
    packet.extend(std::iter::repeat_n(0x77, 40));
    packet
}

pub fn ogg_vorbis() -> Vec<u8> {
    let mut file = Vec::new();
    file.extend(ogg_page(VORBIS_SERIAL, 0, 0x02, 0, &[&vorbis_ident()]));
    file.extend(ogg_page(VORBIS_SERIAL, 1, 0x00, 0, &[&vorbis_comment_packet(), &vorbis_setup()]));
    for seq in 2..6 {
        let mut audio = vec![0x11; 160];
        audio[0] = seq as u8;
        file.extend(ogg_page(VORBIS_SERIAL, seq, 0x00, u64::from(seq) * 4096, &[&audio]));
    }
    file
}

pub fn opus_ident() -> Vec<u8> {
    let mut packet = b"OpusHead".to_vec();
    packet.push(1);
    packet.push(2);
    packet.extend_from_slice(&312u16.to_le_bytes());
    packet.extend_from_slice(&48_000u32.to_le_bytes());
    packet.extend_from_slice(&0i16.to_le_bytes());
    packet.push(0);
    packet
}

pub fn opus_comment_packet() -> Vec<u8> {
    let mut packet = b"OpusTags".to_vec();
    packet.extend(vorbis_comment("libopus 1.4", &[("ARTIST", "Ada"), ("ENCODER", "opusenc")]));
    packet
}

pub fn ogg_opus() -> Vec<u8> {
    let mut file = Vec::new();
    file.extend(ogg_page(OPUS_SERIAL, 0, 0x02, 0, &[&opus_ident()]));
    file.extend(ogg_page(OPUS_SERIAL, 1, 0x00, 0, &[&opus_comment_packet()]));
    for seq in 2..5 {
        file.extend(ogg_page(OPUS_SERIAL, seq, 0x00, u64::from(seq) * 960, &[&[0x22; 100]]));
    }
    file
}

// ---------------------------------------------------------------- WAV

pub fn riff_chunk(id: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut chunk = id.to_vec();
    chunk.extend_from_slice(&(body.len() as u32).to_le_bytes());
    chunk.extend_from_slice(body);
    if body.len() % 2 == 1 {
        chunk.push(0);
    }
    chunk
}

pub fn wav_info() -> Vec<u8> {
    let mut info = b"INFO".to_vec();
    info.extend(riff_chunk(b"IART", b"Ada\0"));
    info.extend(riff_chunk(b"INAM", b"Secret title\0"));
    info.extend(riff_chunk(b"ISFT", b"Sound Forge\0"));
    info
}

pub fn wav_bext() -> Vec<u8> {
    let mut bext = vec![0u8; 602];
    bext[..13].copy_from_slice(b"A description");
    bext[256..259].copy_from_slice(b"Ada");
    bext[320..330].copy_from_slice(b"2020-01-02");
    bext.extend_from_slice(b"A=PCM,F=44100,W=16\0");
    bext
}

pub fn wav_samples() -> Vec<u8> {
    (0..64u16).flat_map(|value| (value * 97).to_le_bytes()).collect()
}

pub fn wav() -> Vec<u8> {
    let samples = wav_samples();
    let mut fmt = Vec::new();
    fmt.extend_from_slice(&1u16.to_le_bytes());
    fmt.extend_from_slice(&1u16.to_le_bytes());
    fmt.extend_from_slice(&44_100u32.to_le_bytes());
    fmt.extend_from_slice(&88_200u32.to_le_bytes());
    fmt.extend_from_slice(&2u16.to_le_bytes());
    fmt.extend_from_slice(&16u16.to_le_bytes());

    let mut body = b"WAVE".to_vec();
    body.extend(riff_chunk(b"fmt ", &fmt));
    body.extend(riff_chunk(b"LIST", &wav_info()));
    body.extend(riff_chunk(b"bext", &wav_bext()));
    body.extend(riff_chunk(b"data", &samples));
    let mut file = b"RIFF".to_vec();
    file.extend_from_slice(&(body.len() as u32).to_le_bytes());
    file.extend(body);
    file
}

// ---------------------------------------------------------------- ISO BMFF

pub fn atom(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let mut out = ((payload.len() + 8) as u32).to_be_bytes().to_vec();
    out.extend_from_slice(kind);
    out.extend_from_slice(payload);
    out
}

pub fn full_atom(kind: &[u8; 4], version: u8, flags: u32, payload: &[u8]) -> Vec<u8> {
    let mut body = vec![version];
    body.extend_from_slice(&flags.to_be_bytes()[1..]);
    body.extend_from_slice(payload);
    atom(kind, &body)
}

pub fn concat(parts: &[Vec<u8>]) -> Vec<u8> {
    parts.concat()
}

fn text_atom(kind: &[u8; 4], value: &str) -> Vec<u8> {
    let mut body = (value.len() as u16).to_be_bytes().to_vec();
    body.extend_from_slice(&[0x55, 0xC4]);
    body.extend_from_slice(value.as_bytes());
    atom(kind, &body)
}

fn data_atom(value: &[u8], kind: u32) -> Vec<u8> {
    let mut body = kind.to_be_bytes().to_vec();
    body.extend_from_slice(&[0; 4]);
    body.extend_from_slice(value);
    atom(b"data", &body)
}

fn ilst(items: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
    atom(b"ilst", &concat(&items.iter().map(|(kind, payload)| atom(kind, payload)).collect::<Vec<_>>()))
}

const XMP_UUID: [u8; 16] = [0xBE, 0x7A, 0xCF, 0xCB, 0x97, 0xA9, 0x42, 0xE8, 0x9C, 0x71, 0x99, 0x94, 0x91, 0xE3, 0xAF, 0xAC];

pub fn xmp_packet() -> Vec<u8> {
    br#"<?xpacket begin="" id="W5M0MpCehiHzreSzNTczkc9d"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
<rdf:Description xmlns:xmp="http://ns.adobe.com/xap/1.0/" xmp:CreatorTool="Adobe Premiere Pro"/>
<rdf:Description xmlns:Iptc4xmpExt="http://iptc.org/std/Iptc4xmpExt/2008-02-29/" Iptc4xmpExt:DigitalSourceType="http://cv.iptc.org/newscodes/digitalsourcetype/trainedAlgorithmicMedia"/>
</rdf:RDF></x:xmpmeta><?xpacket end="w"?>"#
        .to_vec()
}

pub fn bmff_moov(mdat_payload_offset: u32) -> Vec<u8> {
    let mut mvhd = vec![0u8; 96];
    mvhd[0..4].copy_from_slice(&3_700_000_000u32.to_be_bytes());
    mvhd[4..8].copy_from_slice(&3_700_001_000u32.to_be_bytes());
    mvhd[8..12].copy_from_slice(&1000u32.to_be_bytes());
    mvhd[12..16].copy_from_slice(&1000u32.to_be_bytes());
    mvhd[92..96].copy_from_slice(&3u32.to_be_bytes());

    let mut tkhd = vec![0u8; 80];
    tkhd[0..4].copy_from_slice(&3_700_000_500u32.to_be_bytes());
    tkhd[4..8].copy_from_slice(&3_700_000_600u32.to_be_bytes());
    tkhd[8..12].copy_from_slice(&1u32.to_be_bytes());

    let mut mdhd = vec![0u8; 20];
    mdhd[0..4].copy_from_slice(&3_700_000_400u32.to_be_bytes());
    mdhd[8..12].copy_from_slice(&1000u32.to_be_bytes());
    mdhd[16..18].copy_from_slice(&0x55C4u16.to_be_bytes());

    let mut hdlr = vec![0u8; 20];
    hdlr[4..8].copy_from_slice(b"vide");
    hdlr.extend_from_slice(b"VideoHandler\0");

    let mut stco = vec![0u8; 8];
    stco[0..4].copy_from_slice(&1u32.to_be_bytes());
    stco[4..8].copy_from_slice(&mdat_payload_offset.to_be_bytes());

    let stbl = atom(b"stbl", &full_atom(b"stco", 0, 0, &stco));
    let minf = atom(b"minf", &stbl);
    let mdia = atom(b"mdia", &concat(&[full_atom(b"mdhd", 0, 0, &mdhd), full_atom(b"hdlr", 0, 0, &hdlr), minf]));
    let trak = atom(b"trak", &concat(&[full_atom(b"tkhd", 0, 7, &tkhd), mdia]));

    let mut meta_hdlr = vec![0u8; 20];
    meta_hdlr[4..8].copy_from_slice(b"mdir");

    let ilst_items = ilst(&[
        (b"\xA9nam", data_atom(b"Secret Title", 1)),
        (b"\xA9ART", data_atom(b"Ada Lovelace", 1)),
        (b"\xA9xyz", data_atom(b"+52.2297+021.0122/", 1)),
        (b"covr", data_atom(&[0x42; 24], 13)),
    ]);
    let item_list = atom(b"meta", &concat(&[vec![0u8; 4], full_atom(b"hdlr", 0, 0, &meta_hdlr), ilst_items]));

    let mut keys_body = vec![0u8; 4];
    keys_body.extend_from_slice(&2u32.to_be_bytes());
    for key in ["com.apple.quicktime.location.ISO6709", "com.apple.quicktime.make"] {
        keys_body.extend_from_slice(&((key.len() + 8) as u32).to_be_bytes());
        keys_body.extend_from_slice(b"mdta");
        keys_body.extend_from_slice(key.as_bytes());
    }
    let keys = atom(b"keys", &keys_body);
    let mdta_items = atom(
        b"ilst",
        &concat(&[atom(&1u32.to_be_bytes(), &data_atom(b"+52.2297+021.0122/", 1)), atom(&2u32.to_be_bytes(), &data_atom(b"Apple", 1))]),
    );
    let mdta_meta = atom(b"meta", &concat(&[vec![0u8; 4], full_atom(b"hdlr", 0, 0, &meta_hdlr), keys, mdta_items]));

    let mut udta_body = text_atom(b"\xA9nam", "QuickTime Title");
    udta_body.extend(text_atom(b"\xA9swr", "QuickTime 7.6.6"));
    udta_body.extend(text_atom(b"\xA9xyz", "+52.2297+021.0122/"));
    let mut chpl = vec![0u8, 0, 0, 0];
    chpl.extend_from_slice(&[0; 4]);
    chpl.push(1);
    chpl.extend_from_slice(&5_000_000u64.to_be_bytes());
    chpl.push(7);
    chpl.extend_from_slice(b"Opening");
    udta_body.extend(atom(b"chpl", &chpl));
    let mut loci = vec![0u8; 4];
    loci.extend_from_slice(&0x55C4u16.to_be_bytes());
    loci.extend_from_slice(b"Warsaw\0");
    loci.push(0);
    loci.extend_from_slice(&((21.0122f64 * 65_536.0) as i32).to_be_bytes());
    loci.extend_from_slice(&((52.2297f64 * 65_536.0) as i32).to_be_bytes());
    loci.extend_from_slice(&((110.5f64 * 65_536.0) as i32).to_be_bytes());
    loci.extend_from_slice(b"Earth\0\0");
    udta_body.extend(atom(b"loci", &loci));
    let udta = atom(b"udta", &udta_body);

    atom(b"moov", &concat(&[full_atom(b"mvhd", 0, 0, &mvhd), trak, item_list, mdta_meta, udta]))
}

pub fn mp4() -> Vec<u8> {
    let ftyp = atom(b"ftyp", &concat(&[b"isom".to_vec(), 512u32.to_be_bytes().to_vec(), b"isom".to_vec(), b"mp41".to_vec()]));
    let media = vec![0x99u8; 256];
    let mdat = atom(b"mdat", &media);
    let moov = bmff_moov((ftyp.len() + 8) as u32);
    let mut uuid = atom(b"uuid", &concat(&[XMP_UUID.to_vec(), xmp_packet()]));
    uuid[4..8].copy_from_slice(b"uuid");
    concat(&[ftyp, mdat, moov, uuid])
}

pub fn mp4_media() -> Vec<u8> {
    vec![0x99u8; 256]
}

// ---------------------------------------------------------------- EBML

fn ebml_vint_len(first: u8) -> usize {
    first.leading_zeros() as usize + 1
}

pub fn ebml_children(data: &[u8], start: usize, end: usize) -> Vec<(u32, usize, usize)> {
    let mut found = Vec::new();
    let mut at = start;
    while at < end {
        let id_len = ebml_vint_len(data[at]);
        let id = data[at..at + id_len].iter().fold(0u32, |acc, &byte| acc << 8 | u32::from(byte));
        let size_len = ebml_vint_len(data[at + id_len]);
        let mut value = u64::from(data[at + id_len]) & (0xFF >> size_len);
        for &byte in &data[at + id_len + 1..at + id_len + size_len] {
            value = value << 8 | u64::from(byte);
        }
        let body = at + id_len + size_len;
        let mut end_of_element = body + value as usize;
        if end_of_element > end {
            end_of_element = end;
        }
        found.push((id, body, end_of_element));
        at = end_of_element;
        if at <= body {
            break;
        }
    }
    found
}

pub fn ebml_text_at(data: &[u8], start: usize, end: usize) -> String {
    let bytes = &data[start..end];
    let text_end = bytes.iter().position(|&byte| byte == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..text_end]).to_string()
}

pub fn mp4_boxes(data: &[u8], start: usize, end: usize) -> Vec<(String, usize, usize)> {
    let mut found = Vec::new();
    let mut at = start;
    while at + 8 <= end {
        let size = u32::from_be_bytes(data[at..at + 4].try_into().unwrap()) as usize;
        let kind = String::from_utf8_lossy(&data[at + 4..at + 8]).to_string();
        if size < 8 || at + size > end {
            break;
        }
        found.push((kind, at, at + size));
        at += size;
    }
    found
}

pub fn wav_chunks(data: &[u8]) -> Vec<(String, usize, usize)> {
    let mut found = Vec::new();
    let mut at = 12;
    while at + 8 <= data.len() {
        let kind = String::from_utf8_lossy(&data[at..at + 4]).to_string();
        let len = u32::from_le_bytes(data[at + 4..at + 8].try_into().unwrap()) as usize;
        found.push((kind, at + 8, at + 8 + len));
        at += 8 + len + len % 2;
    }
    found
}

pub fn find_one(data: &[u8], start: usize, end: usize, kind: &str) -> Option<(usize, usize)> {
    mp4_boxes(data, start, end).into_iter().find(|(name, _, _)| name == kind).map(|(_, start, end)| (start, end))
}

fn ebml_size_vint(value: usize) -> Vec<u8> {
    for len in 1..=8usize {
        let max = (1usize << (7 * len)) - 1;
        if value < max {
            let encoded = (value as u64) | (1u64 << (7 * len));
            return encoded.to_be_bytes()[8 - len..].to_vec();
        }
    }
    panic!("size too large");
}

fn ebml_id(id: u32) -> Vec<u8> {
    id.to_be_bytes().iter().skip_while(|&&byte| byte == 0).copied().collect()
}

pub fn element(id: u32, payload: &[u8]) -> Vec<u8> {
    let mut out = ebml_id(id);
    out.extend(ebml_size_vint(payload.len()));
    out.extend_from_slice(payload);
    out
}

pub fn uint_element(id: u32, value: u64) -> Vec<u8> {
    let bytes = value.to_be_bytes();
    let start = bytes.iter().position(|&byte| byte != 0).unwrap_or(7);
    element(id, &bytes[start..])
}

pub fn str_element(id: u32, value: &str) -> Vec<u8> {
    element(id, value.as_bytes())
}

pub fn mkv() -> Vec<u8> {
    let mut ebml_header = ebml_id(0x1A45DFA3);
    let body = concat(&[
        uint_element(0x4286, 1),
        uint_element(0x42F7, 1),
        uint_element(0x42F2, 4),
        uint_element(0x42F3, 8),
        str_element(0x4282, "matroska"),
        uint_element(0x4287, 4),
    ]);
    ebml_header.extend(ebml_size_vint(body.len()));
    ebml_header.extend(body);

    let mut info = uint_element(0x2AD7B1, 1_000_000);
    info.extend(str_element(0x7BA9, "Secret production"));
    info.extend(element(0x4461, &(MATROSKA_DATE).to_be_bytes()));
    info.extend(str_element(0x4D80, "libebml v1.4.4"));
    info.extend(str_element(0x5741, "mkvmerge v80"));
    let info = element(0x1549A966, &info);

    let mut video_track = uint_element(0xD7, 1);
    video_track.extend(uint_element(0x73C5, 1));
    video_track.extend(uint_element(0x83, 1));
    video_track.extend(str_element(0x86, "V_VP9"));
    video_track.extend(str_element(0x536E, "Camera A"));
    let video_track = element(0xAE, &video_track);

    let mut subtitle_track = uint_element(0xD7, 2);
    subtitle_track.extend(uint_element(0x83, 0x11));
    subtitle_track.extend(str_element(0x86, "S_TEXT/UTF8"));
    let subtitle_track = element(0xAE, &subtitle_track);

    let tracks = element(0x1654AE6B, &concat(&[video_track, subtitle_track]));

    let mut simple = str_element(0x45A3, "ARTIST");
    simple.extend(str_element(0x4487, "Ada Lovelace"));
    let simple = element(0x67C8, &simple);
    let tags = element(0x1254C367, &element(0x7373, &simple));

    let mut attached = str_element(0x466E, "poster.jpg");
    attached.extend(str_element(0x4660, "image/jpeg"));
    attached.extend(element(0x465C, &[0x42; 40]));
    let attachments = element(0x1941A469, &element(0x61A7, &attached));

    let mut chapter_atom = element(0x91, &(0u64).to_be_bytes());
    chapter_atom.extend(element(0x80, &str_element(0x85, "Introduction")));
    let chapters = element(0x1043A770, &element(0x45B9, &element(0xB6, &chapter_atom)));

    let cluster = element(0x1F43B675, &concat(&[uint_element(0xE7, 0), element(0xA3, &[0x81, 0x00, 0x00, 0x80, 0x55, 0x66])]));

    let segment = element(0x18538067, &concat(&[info, tracks, tags, attachments, chapters, cluster]));
    concat(&[ebml_header, segment])
}

pub const MATROSKA_DATE: i64 = 700_000_000_000_000_000i64;

pub fn mkv_cluster() -> Vec<u8> {
    element(0x1F43B675, &concat(&[uint_element(0xE7, 0), element(0xA3, &[0x81, 0x00, 0x00, 0x80, 0x55, 0x66])]))
}

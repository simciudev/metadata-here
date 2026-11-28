//! Builds the test fixtures in code: real images plus injected metadata.

use std::path::Path;

use image::{DynamicImage, ImageFormat, RgbImage, RgbaImage};
use metadata_here_core::{Entry, ExternalTools, FileFormat, FormatHandler, Input, SanitizeOptions, Sanitized};

pub const WIDTH: u32 = 8;
pub const HEIGHT: u32 = 8;

pub fn pixels() -> RgbImage {
    RgbImage::from_fn(WIDTH, HEIGHT, |x, y| image::Rgb([(x * 31) as u8, (y * 31) as u8, 128]))
}

fn rgba() -> RgbaImage {
    let mut image = RgbaImage::new(WIDTH, HEIGHT);
    for (x, y, pixel) in image.enumerate_pixels_mut() {
        *pixel = image::Rgba([(x * 31) as u8, (y * 31) as u8, 128, 255]);
    }
    image
}

pub fn base_jpeg() -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    DynamicImage::ImageRgb8(pixels()).write_to(&mut out, ImageFormat::Jpeg).expect("jpeg encodes");
    out.into_inner()
}

pub fn base_png() -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    DynamicImage::ImageRgb8(pixels()).write_to(&mut out, ImageFormat::Png).expect("png encodes");
    out.into_inner()
}

pub fn base_gif() -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(rgba()).write_to(&mut out, ImageFormat::Gif).expect("gif encodes");
    out.into_inner()
}

pub fn base_webp() -> Vec<u8> {
    let mut out = Vec::new();
    let image = pixels();
    image::codecs::webp::WebPEncoder::new_lossless(&mut out)
        .encode(image.as_raw(), WIDTH, HEIGHT, image::ExtendedColorType::Rgb8)
        .expect("webp encodes");
    out
}

pub fn xmp_packet() -> Vec<u8> {
    let packet = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
    <rdf:Description xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:xmp="http://ns.adobe.com/xap/1.0/"
      xmlns:exif="http://ns.adobe.com/exif/1.0/" xmlns:Iptc4xmpExt="http://iptc.org/std/Iptc4xmpExt/2008-02-29/"
      xmp:CreatorTool="Midjourney" exif:GPSLatitude="52,13.5N"
      Iptc4xmpExt:DigitalSourceType="http://cv.iptc.org/newscodes/digitalsourcetype/trainedAlgorithmicMedia">
      <dc:creator><rdf:Seq><rdf:li>Ada Lovelace</rdf:li></rdf:Seq></dc:creator>
      <dc:title><rdf:Alt><rdf:li xml:lang="x-default">Holiday photo</rdf:li></rdf:Alt></dc:title>
    </rdf:Description></rdf:RDF></x:xmpmeta>"#;
    packet.as_bytes().to_vec()
}

pub fn c2pa_jumbf() -> Vec<u8> {
    let mut bytes = b"\x00\x00\x00\x58jumb\x00\x00\x00\x20jumdc2pa\x11\x00\x10\x80\x00\x00\xaa\x00\x38\x9b\x71".to_vec();
    bytes.extend_from_slice(b"\xa2\x6fclaim_generator\x6dAdobe Firefly\x78\x18claim_generator_info\x81\xa1\x64name\x69Firefly 3");
    bytes.extend_from_slice(b"\x78\x4bhttp://cv.iptc.org/newscodes/digitalsourcetype/trainedAlgorithmicMedia");
    bytes.extend_from_slice(b"\x00\x00\x00\x00");
    bytes
}

/// Photoshop image resources holding an IPTC record and a thumbnail resource.
pub fn photoshop_iptc() -> Vec<u8> {
    let mut iim = Vec::new();
    for (dataset, value) in [
        (80u8, "Ada Lovelace"),
        (90, "Warsaw"),
        (101, "Poland"),
        (25, "travel"),
        (25, "family"),
        (120, "A holiday caption"),
        (116, "(c) Ada Lovelace"),
    ] {
        iim.extend_from_slice(&[0x1C, 2, dataset]);
        iim.extend_from_slice(&(value.len() as u16).to_be_bytes());
        iim.extend_from_slice(value.as_bytes());
    }
    let mut resources = resource(0x0404, &iim);
    resources.extend_from_slice(&resource(0x040C, b"fake thumbnail bytes"));
    resources
}

fn resource(id: u16, data: &[u8]) -> Vec<u8> {
    let mut bytes = b"8BIM".to_vec();
    bytes.extend_from_slice(&id.to_be_bytes());
    bytes.extend_from_slice(&[0, 0]);
    bytes.extend_from_slice(&(data.len() as u32).to_be_bytes());
    bytes.extend_from_slice(data);
    if data.len() % 2 == 1 {
        bytes.push(0);
    }
    bytes
}

pub fn icc_profile(name: &str) -> Vec<u8> {
    let mut data = name.as_bytes().to_vec();
    data.push(0);
    let mut tag = Vec::new();
    tag.extend_from_slice(b"desc");
    tag.extend_from_slice(&[0; 4]);
    tag.extend_from_slice(&(data.len() as u32).to_be_bytes());
    tag.extend_from_slice(&data);
    tag.extend_from_slice(&[0; 78]);
    profile(&tag)
}

pub fn icc_profile_v4(name: &str) -> Vec<u8> {
    let utf16: Vec<u8> = name.encode_utf16().chain([0u16]).flat_map(u16::to_be_bytes).collect();
    let mut tag = Vec::new();
    tag.extend_from_slice(b"mluc");
    tag.extend_from_slice(&[0; 4]);
    tag.extend_from_slice(&1u32.to_be_bytes());
    tag.extend_from_slice(&12u32.to_be_bytes());
    tag.extend_from_slice(b"enUS");
    tag.extend_from_slice(&(utf16.len() as u32).to_be_bytes());
    tag.extend_from_slice(&28u32.to_be_bytes());
    tag.extend_from_slice(&utf16);
    profile(&tag)
}

fn profile(tag: &[u8]) -> Vec<u8> {
    let mut data = vec![0; 128];
    data[4..8].copy_from_slice(b"\0\0\0\0");
    data[8..12].copy_from_slice(&0x0430_0000u32.to_be_bytes());
    data[12..16].copy_from_slice(b"mntr");
    data[16..20].copy_from_slice(b"RGB ");
    data[20..24].copy_from_slice(b"XYZ ");
    data[36..40].copy_from_slice(b"acsp");
    data.extend_from_slice(&1u32.to_be_bytes());
    let offset = 128 + 4 + 12;
    data.extend_from_slice(b"desc");
    data.extend_from_slice(&(offset as u32).to_be_bytes());
    data.extend_from_slice(&(tag.len() as u32).to_be_bytes());
    data.extend_from_slice(tag);
    let size = data.len() as u32;
    data[..4].copy_from_slice(&size.to_be_bytes());
    data
}

const THUMBNAIL: &[u8] = b"\xFF\xD8\xFF\xDB\x00thumb-nail\xFF\xD9";

enum Record {
    Data { tag: u16, kind: u16, count: u32, value: Vec<u8> },
    Pointer { tag: u16 },
}

struct Writer {
    little_endian: bool,
    out: Vec<u8>,
}

struct IfdRef {
    offset: usize,
    next: usize,
    pointers: Vec<(u16, usize)>,
}

impl IfdRef {
    fn pointer(&self, tag: u16) -> usize {
        self.pointers.iter().find(|(kind, _)| *kind == tag).expect("the pointer was declared").1
    }
}

impl Writer {
    fn new(little_endian: bool) -> Self {
        let mut out = if little_endian { b"II*\0".to_vec() } else { b"MM\0*".to_vec() };
        out.extend_from_slice(&[0; 4]);
        Self { little_endian, out }
    }

    fn u16(&mut self, value: u16) {
        let bytes = if self.little_endian { value.to_le_bytes() } else { value.to_be_bytes() };
        self.out.extend_from_slice(&bytes);
    }

    fn u32(&mut self, value: u32) {
        let bytes = if self.little_endian { value.to_le_bytes() } else { value.to_be_bytes() };
        self.out.extend_from_slice(&bytes);
    }

    fn patch(&mut self, at: usize, value: u32) {
        let bytes = if self.little_endian { value.to_le_bytes() } else { value.to_be_bytes() };
        self.out[at..at + 4].copy_from_slice(&bytes);
    }

    fn append(&mut self, data: &[u8]) -> usize {
        let at = self.out.len();
        self.out.extend_from_slice(data);
        at
    }

    fn ifd(&mut self, entries: Vec<Record>) -> IfdRef {
        let offset = self.out.len();
        self.u16(entries.len() as u16);
        let mut pointers = Vec::new();
        let mut pending = Vec::new();
        for entry in entries {
            let value_at = self.out.len() + 8;
            match entry {
                Record::Pointer { tag } => {
                    self.u16(tag);
                    self.u16(4);
                    self.u32(1);
                    pointers.push((tag, value_at));
                    self.u32(0);
                }
                Record::Data { tag, kind, count, value } => {
                    self.u16(tag);
                    self.u16(kind);
                    self.u32(count);
                    if value.len() <= 4 {
                        let mut padded = value;
                        padded.resize(4, 0);
                        self.out.extend_from_slice(&padded);
                    } else {
                        pending.push((value_at, value));
                        self.u32(0);
                    }
                }
            }
        }
        let next = self.out.len();
        self.u32(0);
        for (at, value) in pending {
            let offset = self.out.len() as u32;
            self.patch(at, offset);
            self.out.extend_from_slice(&value);
        }
        IfdRef { offset, next, pointers }
    }
}

fn text(tag: u16, value: &str) -> Record {
    let mut bytes = value.as_bytes().to_vec();
    bytes.push(0);
    Record::Data { tag, kind: 2, count: bytes.len() as u32, value: bytes }
}

fn short(little_endian: bool, tag: u16, values: &[u16]) -> Record {
    let bytes = values.iter().flat_map(|value| if little_endian { value.to_le_bytes() } else { value.to_be_bytes() }).collect();
    Record::Data { tag, kind: 3, count: values.len() as u32, value: bytes }
}

fn long(little_endian: bool, tag: u16, values: &[u32]) -> Record {
    let bytes = values.iter().flat_map(|value| if little_endian { value.to_le_bytes() } else { value.to_be_bytes() }).collect();
    Record::Data { tag, kind: 4, count: values.len() as u32, value: bytes }
}

fn rational(little_endian: bool, tag: u16, values: &[(u32, u32)]) -> Record {
    let bytes = values
        .iter()
        .flat_map(|(numerator, denominator)| [*numerator, *denominator])
        .flat_map(|value| if little_endian { value.to_le_bytes() } else { value.to_be_bytes() })
        .collect();
    Record::Data { tag, kind: 5, count: values.len() as u32, value: bytes }
}

fn undefined(tag: u16, value: &[u8]) -> Record {
    Record::Data { tag, kind: 7, count: value.len() as u32, value: value.to_vec() }
}

fn window_text(little_endian: bool, tag: u16, value: &str) -> Record {
    let bytes =
        value.encode_utf16().chain([0u16]).flat_map(|unit| if little_endian { unit.to_le_bytes() } else { unit.to_be_bytes() }).collect();
    let count = value.encode_utf16().count() as u32 + 1;
    Record::Data { tag, kind: 1, count: count * 2, value: bytes }
}

/// A TIFF structure with device, author, time, GPS, XMP, IPTC, Photoshop, ICC
/// and thumbnail metadata, optionally carrying an 8x8 RGB image.
pub fn tiff_bytes(little_endian: bool, orientation: u16, with_image: bool) -> Vec<u8> {
    let mut writer = Writer::new(little_endian);
    let mut ifd0 = vec![
        short(little_endian, 0x0100, &[WIDTH as u16]),
        short(little_endian, 0x0101, &[HEIGHT as u16]),
        short(little_endian, 0x0102, &[8, 8, 8]),
        short(little_endian, 0x0103, &[1]),
        short(little_endian, 0x0106, &[2]),
        short(little_endian, 0x0112, &[orientation]),
        short(little_endian, 0x0115, &[3]),
        short(little_endian, 0x0116, &[HEIGHT as u16]),
        long(little_endian, 0x0117, &[WIDTH * HEIGHT * 3]),
        rational(little_endian, 0x011a, &[(72, 1)]),
        rational(little_endian, 0x011b, &[(72, 1)]),
        short(little_endian, 0x011c, &[1]),
        short(little_endian, 0x0128, &[2]),
        text(0x010f, "Canon"),
        text(0x0110, "Canon EOS R5"),
        text(0x0131, "Adobe Lightroom 13.0"),
        text(0x0132, "2024:05:04 12:34:56"),
        text(0x013b, "Ada Lovelace"),
        text(0x8298, "(c) Ada Lovelace"),
        window_text(little_endian, 0x9c9d, "Ada"),
        undefined(0x02bc, &xmp_packet()),
        undefined(0x83bb, &photoshop_iptc()),
        undefined(0x8649, &photoshop_iptc()),
        undefined(0x8773, &icc_profile("Display P3")),
    ];
    if with_image {
        ifd0.push(Record::Pointer { tag: 0x0111 });
    }
    ifd0.push(Record::Pointer { tag: 0x8769 });
    ifd0.push(Record::Pointer { tag: 0x8825 });
    let page = writer.ifd(ifd0);

    let exif = writer.ifd(vec![
        text(0xa000, "0100"),
        text(0x9003, "2024:05:04 12:34:56"),
        long(little_endian, 0xa002, &[WIDTH]),
        long(little_endian, 0xa003, &[HEIGHT]),
        undefined(0x927c, b"CANONXYZ"),
    ]);
    let gps = writer.ifd(vec![
        text(0x0001, "N"),
        rational(little_endian, 0x0002, &[(52, 1), (13, 1), (3000, 100)]),
        text(0x0003, "E"),
        rational(little_endian, 0x0004, &[(21, 1), (0, 1), (1200, 100)]),
    ]);
    let thumbnail = writer.ifd(vec![
        short(little_endian, 0x0103, &[6]),
        long(little_endian, 0x0202, &[THUMBNAIL.len() as u32]),
        Record::Pointer { tag: 0x0201 },
    ]);
    let thumbnail_data = writer.append(THUMBNAIL);
    let image_data = with_image.then(|| {
        let image = pixels();
        writer.append(image.as_raw())
    });

    writer.patch(4, page.offset as u32);
    writer.patch(page.next, thumbnail.offset as u32);
    writer.patch(page.pointer(0x8769), exif.offset as u32);
    writer.patch(page.pointer(0x8825), gps.offset as u32);
    writer.patch(thumbnail.pointer(0x0201), thumbnail_data as u32);
    if let Some(at) = image_data {
        writer.patch(page.pointer(0x0111), at as u32);
    }
    writer.out
}

/// An EXIF block: the same structure without image or thumbnail data.
pub fn exif_tiff(little_endian: bool, orientation: u16) -> Vec<u8> {
    tiff_bytes(little_endian, orientation, false)
}

fn image_page(little_endian: bool, extra: Vec<Record>) -> Vec<Record> {
    let mut entries = vec![
        short(little_endian, 0x0100, &[WIDTH as u16]),
        short(little_endian, 0x0101, &[HEIGHT as u16]),
        short(little_endian, 0x0102, &[8, 8, 8]),
        short(little_endian, 0x0103, &[1]),
        short(little_endian, 0x0106, &[2]),
        short(little_endian, 0x0112, &[1]),
        short(little_endian, 0x0115, &[3]),
        short(little_endian, 0x0116, &[HEIGHT as u16]),
        long(little_endian, 0x0117, &[WIDTH * HEIGHT * 3]),
        short(little_endian, 0x011c, &[1]),
        short(little_endian, 0x0128, &[2]),
    ];
    entries.extend(extra);
    entries.push(Record::Pointer { tag: 0x0111 });
    entries
}

/// A two-page TIFF whose second page is a real image, not a thumbnail.
pub fn tiff_multipage(little_endian: bool) -> Vec<u8> {
    let mut writer = Writer::new(little_endian);
    let first = writer.ifd(image_page(little_endian, vec![text(0x010f, "Canon")]));
    let second = writer.ifd(image_page(little_endian, vec![text(0x010f, "Nikon"), text(0x013b, "Ada Lovelace")]));
    let first_data = writer.append(pixels().as_raw());
    let second_data = writer.append(pixels().as_raw());
    writer.patch(4, first.offset as u32);
    writer.patch(first.next, second.offset as u32);
    writer.patch(first.pointer(0x0111), first_data as u32);
    writer.patch(second.pointer(0x0111), second_data as u32);
    writer.out
}

/// A minimal looping extension, which a cleaned GIF must keep.
pub fn gif_loop() -> Vec<u8> {
    vec![0x21, 0xFF, 0x0B, b'N', b'E', b'T', b'S', b'C', b'A', b'P', b'E', b'2', b'.', b'0', 0x03, 0x01, 0x00, 0x00, 0x00]
}

/// Runs a handler's inspection over in-memory bytes.
pub fn inspect(handler: &dyn FormatHandler, bytes: &[u8], format: FileFormat) -> Vec<Entry> {
    let tools = ExternalTools::none();
    handler.inspect(&Input { bytes, path: Path::new("fixture"), format, tools: &tools }).expect("inspection succeeds")
}

/// Runs a handler's sanitizing over in-memory bytes.
pub fn clean(handler: &dyn FormatHandler, bytes: &[u8], format: FileFormat, options: &SanitizeOptions) -> (Vec<u8>, Sanitized) {
    let tools = ExternalTools::none();
    let input = Input { bytes, path: Path::new("fixture"), format, tools: &tools };
    let mut out = Vec::new();
    let sanitized = handler.sanitize(&input, &mut out, options).expect("sanitizing succeeds");
    (out, sanitized)
}

/// Fails when the cleaned bytes no longer decode to the same pixels.
pub fn assert_same_pixels(before: &[u8], after: &[u8]) {
    let before = image::load_from_memory(before).expect("the original decodes").to_rgba8();
    let after = image::load_from_memory(after).expect("the cleaned copy decodes").to_rgba8();
    assert_eq!(before.dimensions(), after.dimensions());
    assert!(before.as_raw() == after.as_raw(), "the cleaned copy has different pixels");
}

pub fn keys(entries: &[Entry]) -> Vec<String> {
    entries.iter().map(Entry::key).collect()
}

fn insert_after_start(bytes: &[u8], at: usize, insert: &[u8]) -> Vec<u8> {
    let mut out = bytes[..at].to_vec();
    out.extend_from_slice(insert);
    out.extend_from_slice(&bytes[at..]);
    out
}

pub fn jpeg_segment(marker: u8, payload: &[u8]) -> Vec<u8> {
    let mut bytes = vec![0xFF, marker];
    bytes.extend_from_slice(&((payload.len() + 2) as u16).to_be_bytes());
    bytes.extend_from_slice(payload);
    bytes
}

pub fn jfif(thumbnail: Option<(u8, u8)>) -> Vec<u8> {
    let mut payload = b"JFIF\0\x01\x02\x01".to_vec();
    payload.extend_from_slice(&[0x00, 0x48, 0x00, 0x48]);
    let (x, y) = thumbnail.unwrap_or((0, 0));
    payload.extend_from_slice(&[x, y]);
    payload.extend_from_slice(&vec![0x7F; usize::from(x) * usize::from(y) * 3]);
    payload
}

pub fn exif_payload(tiff: &[u8]) -> Vec<u8> {
    let mut payload = b"Exif\0\0".to_vec();
    payload.extend_from_slice(tiff);
    payload
}

pub fn xmp_payload() -> Vec<u8> {
    let mut payload = b"http://ns.adobe.com/xap/1.0/\0".to_vec();
    payload.extend_from_slice(&xmp_packet());
    payload
}

pub fn icc_payload() -> Vec<u8> {
    let mut payload = b"ICC_PROFILE\0\x01\x01".to_vec();
    payload.extend_from_slice(&icc_profile("Display P3"));
    payload
}

pub fn photoshop_payload() -> Vec<u8> {
    let mut payload = b"Photoshop 3.0\0".to_vec();
    payload.extend_from_slice(&photoshop_iptc());
    payload
}

pub fn c2pa_segments() -> Vec<Vec<u8>> {
    let jumbf = c2pa_jumbf();
    let (first, second) = jumbf.split_at(jumbf.len() / 2);
    [first, second].iter().map(|chunk| jpeg_segment(0xEB, &[b"JP".as_slice(), &0u16.to_be_bytes(), chunk].concat())).collect()
}

/// A JPEG carrying every metadata kind the handler removes.
pub fn jpeg_with_metadata() -> Vec<u8> {
    let base = base_jpeg();
    let mut bytes = base[..2].to_vec();
    bytes.extend_from_slice(&jpeg_segment(0xE0, &jfif(Some((2, 2)))));
    bytes.extend_from_slice(&jpeg_segment(0xE0, &[b"JFXX\0\x10".as_slice(), &[0xAA; 40]].concat()));
    bytes.extend_from_slice(&jpeg_segment(0xE1, &exif_payload(&exif_tiff(false, 6))));
    bytes.extend_from_slice(&jpeg_segment(0xE1, &xmp_payload()));
    bytes.extend_from_slice(&jpeg_segment(0xE2, &icc_payload()));
    bytes.extend_from_slice(&jpeg_segment(0xED, &photoshop_payload()));
    bytes.extend_from_slice(&jpeg_segment(0xFE, b"A holiday comment"));
    for segment in c2pa_segments() {
        bytes.extend_from_slice(&segment);
    }
    bytes.extend_from_slice(&base[2..]);
    bytes.extend_from_slice(b"secondary image trailer");
    bytes
}

pub fn png_chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut crc = crc32fast::Hasher::new();
    crc.update(kind);
    crc.update(data);
    let mut bytes = (data.len() as u32).to_be_bytes().to_vec();
    bytes.extend_from_slice(kind);
    bytes.extend_from_slice(data);
    bytes.extend_from_slice(&crc.finalize().to_be_bytes());
    bytes
}

fn deflate(data: &[u8]) -> Vec<u8> {
    miniz_oxide::deflate::compress_to_vec_zlib(data, 6)
}

fn itxt_chunk(keyword: &str, compressed: bool) -> Vec<u8> {
    let packet = xmp_packet();
    let mut data = keyword.as_bytes().to_vec();
    data.push(0);
    if compressed {
        data.extend_from_slice(&[1, 0, 0, 0]);
        data.extend_from_slice(&deflate(&packet));
    } else {
        data.extend_from_slice(&[0, 0, 0, 0]);
        data.extend_from_slice(&packet);
    }
    png_chunk(b"iTXt", &data)
}

/// A PNG carrying every metadata chunk the handler removes.
pub fn png_with_metadata(compressed_text: bool) -> Vec<u8> {
    let base = base_png();
    let mut chunks = png_chunk(b"tEXt", b"Author\0Ada Lovelace");
    chunks.extend_from_slice(&png_chunk(b"tEXt", b"parameters\0steps: 30"));
    if compressed_text {
        let mut ztxt = b"Comment\0\0".to_vec();
        ztxt.extend_from_slice(&deflate(b"A compressed comment"));
        chunks.extend_from_slice(&png_chunk(b"zTXt", &ztxt));
    }
    chunks.extend_from_slice(&itxt_chunk("XML:com.adobe.xmp", compressed_text));
    chunks.extend_from_slice(&png_chunk(b"eXIf", &exif_tiff(true, 3)));
    chunks.extend_from_slice(&png_chunk(b"tIME", &[0x07, 0xE8, 5, 4, 12, 34, 56]));
    let mut iccp = b"Display P3\0\0".to_vec();
    iccp.extend_from_slice(&deflate(&icc_profile("Display P3")));
    chunks.extend_from_slice(&png_chunk(b"iCCP", &iccp));
    chunks.extend_from_slice(&png_chunk(b"caBX", &c2pa_jumbf()));
    chunks.extend_from_slice(&png_chunk(b"zZzZ", b"unknown ancillary"));
    let after_signature = 8 + 25;
    insert_after_start(&base, after_signature, &chunks)
}

pub fn webp_chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut bytes = kind.to_vec();
    bytes.extend_from_slice(&(data.len() as u32).to_le_bytes());
    bytes.extend_from_slice(data);
    if data.len() % 2 == 1 {
        bytes.push(0);
    }
    bytes
}

/// A WebP with a VP8X header and every metadata chunk the handler removes.
pub fn webp_with_metadata(orientation: u16) -> Vec<u8> {
    let base = base_webp();
    let chunks_at = 12;
    let mut bytes = base[..chunks_at].to_vec();
    let mut canvas = vec![0x20 | 0x08 | 0x04, 0, 0, 0];
    canvas.extend_from_slice(&(WIDTH - 1).to_le_bytes()[..3]);
    canvas.extend_from_slice(&(HEIGHT - 1).to_le_bytes()[..3]);
    bytes.extend_from_slice(&webp_chunk(b"VP8X", &canvas));
    bytes.extend_from_slice(&base[chunks_at..]);
    bytes.extend_from_slice(&webp_chunk(b"EXIF", &exif_payload(&exif_tiff(true, orientation))));
    bytes.extend_from_slice(&webp_chunk(b"XMP ", &xmp_packet()));
    bytes.extend_from_slice(&webp_chunk(b"ICCP", &icc_profile_v4("sRGB IEC61966-2.1")));
    bytes.extend_from_slice(&webp_chunk(b"ZzZz", b"vendor chunk"));
    let size = (bytes.len() - 8) as u32;
    bytes[4..8].copy_from_slice(&size.to_le_bytes());
    bytes
}

/// Encodes data as GIF sub-blocks, each prefixed with its length.
pub fn sub_blocks(data: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for chunk in data.chunks(255) {
        bytes.push(chunk.len() as u8);
        bytes.extend_from_slice(chunk);
    }
    bytes.push(0);
    bytes
}

pub fn gif_extension(label: u8, data: &[u8]) -> Vec<u8> {
    let mut bytes = vec![0x21, label];
    bytes.extend_from_slice(data);
    bytes
}

/// A GIF whose comment and XMP application extensions are removed.
pub fn gif_with_metadata() -> Vec<u8> {
    let base = base_gif();
    let mut bytes = gif_loop();
    bytes.extend_from_slice(&gif_extension(0xFE, &sub_blocks(b"A holiday comment")));
    let mut packet = xmp_packet();
    packet.push(0x01);
    packet.extend(0..=255u8);
    let mut data = vec![0x0B];
    data.extend_from_slice(b"XMP DataXMP");
    data.extend_from_slice(&sub_blocks(&packet));
    bytes.extend_from_slice(&gif_extension(0xFF, &data));
    let trailer = base.len() - 1;
    insert_after_start(&base, trailer, &bytes)
}

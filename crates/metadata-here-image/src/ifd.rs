//! A small reader for TIFF image file directories, in either byte order.

use std::ops::Range;

use exif::{Rational, SRational, Value};

use crate::bytes::{be_u16, be_u32, le_u16, le_u32};

const ENTRY_SIZE: usize = 12;
const MAX_DISPLAYED_VALUES: usize = 1024;

#[derive(Clone, Copy)]
pub struct Tiff<'a> {
    pub bytes: &'a [u8],
    little_endian: bool,
}

pub struct Ifd {
    pub offset: usize,
    pub entries: Vec<IfdEntry>,
}

#[derive(Debug, Clone, Copy)]
pub struct IfdEntry {
    pub tag: u16,
    pub kind: u16,
    pub count: u32,
    /// Offset of the 12-byte entry itself.
    pub position: usize,
}

impl<'a> Tiff<'a> {
    /// Reads a classic TIFF header; BigTIFF and anything else yields `None`.
    pub fn new(bytes: &'a [u8]) -> Option<Self> {
        let little_endian = match bytes.get(..4)? {
            b"II*\0" => true,
            b"MM\0*" => false,
            _ => return None,
        };
        Some(Self { bytes, little_endian })
    }

    pub fn is_little_endian(&self) -> bool {
        self.little_endian
    }

    pub fn u16(&self, at: usize) -> Option<u16> {
        if self.little_endian { le_u16(self.bytes, at) } else { be_u16(self.bytes, at) }
    }

    pub fn u32(&self, at: usize) -> Option<u32> {
        if self.little_endian { le_u32(self.bytes, at) } else { be_u32(self.bytes, at) }
    }

    pub fn u32_bytes(&self, value: u32) -> [u8; 4] {
        if self.little_endian { value.to_le_bytes() } else { value.to_be_bytes() }
    }

    pub fn u16_bytes(&self, value: u16) -> [u8; 2] {
        if self.little_endian { value.to_le_bytes() } else { value.to_be_bytes() }
    }

    pub fn first_ifd(&self) -> Option<usize> {
        self.u32(4).map(|offset| offset as usize)
    }

    /// Reads the directory at `offset`; entries with unknown types make it invalid.
    pub fn ifd(&self, offset: usize) -> Option<Ifd> {
        let count = usize::from(self.u16(offset)?);
        let end = offset.checked_add(6 + count * ENTRY_SIZE)?;
        if end > self.bytes.len() {
            return None;
        }
        let entries = (0..count)
            .map(|index| {
                let position = offset + 2 + index * ENTRY_SIZE;
                let entry = IfdEntry { tag: self.u16(position)?, kind: self.u16(position + 2)?, count: self.u32(position + 4)?, position };
                entry.unit_size().map(|_| entry)
            })
            .collect::<Option<Vec<_>>>()?;
        Some(Ifd { offset, entries })
    }

    fn decode<const N: usize, T>(&self, raw: &[u8], convert: impl Fn([u8; N], bool) -> T) -> Vec<T> {
        raw.chunks_exact(N).filter_map(|chunk| chunk.try_into().ok()).map(|array| convert(array, self.little_endian)).collect()
    }
}

fn fraction(bytes: [u8; 8], little_endian: bool) -> (u32, u32) {
    let [n0, n1, n2, n3, d0, d1, d2, d3] = bytes;
    let word = |b: [u8; 4]| if little_endian { u32::from_le_bytes(b) } else { u32::from_be_bytes(b) };
    (word([n0, n1, n2, n3]), word([d0, d1, d2, d3]))
}

impl Ifd {
    /// The bytes of the entry table, including the count and next-IFD pointer.
    pub fn range(&self) -> Range<usize> {
        self.offset..self.offset + 6 + self.entries.len() * ENTRY_SIZE
    }

    pub fn next(&self, tiff: &Tiff<'_>) -> Option<usize> {
        tiff.u32(self.range().end - 4).map(|offset| offset as usize)
    }

    pub fn find(&self, tag: u16) -> Option<&IfdEntry> {
        self.entries.iter().find(|entry| entry.tag == tag)
    }
}

impl IfdEntry {
    fn unit_size(&self) -> Option<usize> {
        match self.kind {
            1 | 2 | 6 | 7 => Some(1),
            3 | 8 => Some(2),
            4 | 9 | 11 | 13 => Some(4),
            5 | 10 | 12 => Some(8),
            _ => None,
        }
    }

    fn len(&self) -> Option<usize> {
        self.unit_size()?.checked_mul(self.count as usize)
    }

    pub fn is_inline(&self) -> bool {
        self.len().is_some_and(|len| len <= 4)
    }

    /// Where the value bytes live; small values sit inside the entry itself.
    pub fn value_range(&self, tiff: &Tiff<'_>) -> Option<Range<usize>> {
        let len = self.len()?;
        let start = if len <= 4 { self.position + 8 } else { tiff.u32(self.position + 8)? as usize };
        let end = start.checked_add(len)?;
        (end <= tiff.bytes.len()).then_some(start..end)
    }

    pub fn bytes<'a>(&self, tiff: &Tiff<'a>) -> Option<&'a [u8]> {
        tiff.bytes.get(self.value_range(tiff)?)
    }

    pub fn uint(&self, tiff: &Tiff<'_>, index: usize) -> Option<u32> {
        if index >= self.count as usize {
            return None;
        }
        let start = self.value_range(tiff)?.start;
        match self.kind {
            3 => tiff.u16(start + index * 2).map(u32::from),
            4 | 13 => tiff.u32(start + index * 4),
            _ => None,
        }
    }

    pub fn uints<'t>(&self, tiff: &'t Tiff<'_>) -> impl Iterator<Item = u32> + 't {
        let entry = *self;
        (0..self.count as usize).map_while(move |index| entry.uint(tiff, index))
    }

    /// Decodes the value for display, keeping at most a screenful of elements.
    pub fn value(&self, tiff: &Tiff<'_>) -> Option<Value> {
        let raw = self.bytes(tiff)?;
        let shown = if self.kind == 2 { raw.len() } else { raw.len().min(MAX_DISPLAYED_VALUES * self.unit_size()?) };
        let raw = &raw[..shown];
        Some(match self.kind {
            1 => Value::Byte(raw.to_vec()),
            2 => Value::Ascii(raw.split(|&b| b == 0).filter(|part| !part.is_empty()).map(<[u8]>::to_vec).collect()),
            3 => Value::Short(tiff.decode(raw, |b, le| if le { u16::from_le_bytes(b) } else { u16::from_be_bytes(b) })),
            4 | 13 => Value::Long(tiff.decode(raw, |b, le| if le { u32::from_le_bytes(b) } else { u32::from_be_bytes(b) })),
            5 => Value::Rational(tiff.decode(raw, |b, le| {
                let (num, denom) = fraction(b, le);
                Rational { num, denom }
            })),
            6 => Value::SByte(raw.iter().map(|&b| b as i8).collect()),
            7 => Value::Undefined(raw.to_vec(), 0),
            8 => Value::SShort(tiff.decode(raw, |b, le| if le { i16::from_le_bytes(b) } else { i16::from_be_bytes(b) })),
            9 => Value::SLong(tiff.decode(raw, |b, le| if le { i32::from_le_bytes(b) } else { i32::from_be_bytes(b) })),
            10 => Value::SRational(tiff.decode(raw, |b, le| {
                let (num, denom) = fraction(b, le);
                SRational { num: num as i32, denom: denom as i32 }
            })),
            11 => Value::Float(tiff.decode(raw, |b, le| if le { f32::from_le_bytes(b) } else { f32::from_be_bytes(b) })),
            12 => Value::Double(tiff.decode(raw, |b, le| if le { f64::from_le_bytes(b) } else { f64::from_be_bytes(b) })),
            _ => return None,
        })
    }
}

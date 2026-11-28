//! EBML primitives for Matroska and WebM.

use std::ops::Range;

use metadata_here_core::{Error, FileFormat, Result};

pub(crate) const SEGMENT: u32 = 0x1853_8067;
pub(crate) const CLUSTER: u32 = 0x1F43_B675;
pub(crate) const VOID: u32 = 0xEC;
pub(crate) const CRC32: u32 = 0xBF;

const TOP_LEVEL_MARKERS: [u32; 9] =
    [CLUSTER, 0x1C53_BB6B, 0x1254_C367, 0x1941_A469, 0x1043_A770, 0x114D_9B74, 0x1549_A966, 0x1654_AE6B, 0x1A45_DFA3];

/// One EBML element, with its payload range.
pub(crate) struct Element {
    pub(crate) id: u32,
    pub(crate) start: usize,
    pub(crate) data: Range<usize>,
    pub(crate) end: usize,
}

impl Element {
    pub(crate) fn len(&self) -> usize {
        self.end - self.start
    }
}

pub(crate) fn children(data: &[u8], range: Range<usize>) -> Result<Vec<Element>> {
    let mut found = Vec::new();
    let mut at = range.start;
    while at < range.end {
        let Some((id, id_len)) = read_id(data, at) else {
            break;
        };
        let Some((size, size_len, unknown)) = read_size(data, at + id_len) else {
            break;
        };
        let body_start = at + id_len + size_len;
        let end = if unknown {
            match id {
                CLUSTER => cluster_end(data, body_start, range.end),
                _ => range.end,
            }
        } else {
            body_start.checked_add(size).filter(|&end| end <= range.end).ok_or_else(|| {
                Error::malformed(FileFormat::Mkv, format!("the EBML element {id:#X} at byte {at} runs past its container"))
            })?
        };
        if end <= at {
            break;
        }
        found.push(Element { id, start: at, data: body_start..end, end });
        at = end;
    }
    Ok(found)
}

fn cluster_end(data: &[u8], from: usize, limit: usize) -> usize {
    let mut at = from;
    while at < limit {
        let Some((id, id_len)) = read_id(data, at) else {
            return limit;
        };
        if TOP_LEVEL_MARKERS.contains(&id) {
            return at;
        }
        let Some((size, size_len, unknown)) = read_size(data, at + id_len) else {
            return limit;
        };
        if unknown {
            return limit;
        }
        at += id_len + size_len + size;
    }
    limit
}

pub(crate) fn read_id(data: &[u8], at: usize) -> Option<(u32, usize)> {
    let first = *data.get(at)?;
    let len = first.leading_zeros() as usize + 1;
    if len > 4 {
        return None;
    }
    let bytes = data.get(at..at + len)?;
    Some((bytes.iter().fold(0u32, |acc, &byte| acc << 8 | u32::from(byte)), len))
}

pub(crate) fn read_size(data: &[u8], at: usize) -> Option<(usize, usize, bool)> {
    let first = *data.get(at)?;
    let len = first.leading_zeros() as usize + 1;
    if len > 8 {
        return None;
    }
    let bytes = data.get(at..at + len)?;
    let mut value: u64 = u64::from(first) & (0xFF >> len);
    for &byte in &bytes[1..] {
        value = value << 8 | u64::from(byte);
    }
    let unknown = value == (1u64 << (7 * len)) - 1;
    Some((usize::try_from(value).unwrap_or(usize::MAX), len, unknown))
}

/// A Void element of exactly `total` bytes, or `None` when that is impossible.
pub(crate) fn void(total: usize) -> Option<Vec<u8>> {
    for len in 1..=8usize {
        let Some(payload) = total.checked_sub(1 + len) else {
            continue;
        };
        let max = (1u64 << (7 * len)) - 2;
        if payload as u64 > max {
            continue;
        }
        let mut out = Vec::with_capacity(1 + len);
        out.push(VOID as u8);
        let value = payload as u64 | (1u64 << (7 * len));
        out.extend_from_slice(&value.to_be_bytes()[8 - len..]);
        return Some(out);
    }
    None
}

pub(crate) fn uint(data: &[u8], element: &Element) -> Option<u64> {
    let bytes = data.get(element.data.clone())?;
    if bytes.is_empty() || bytes.len() > 8 {
        return None;
    }
    Some(bytes.iter().fold(0u64, |acc, &byte| acc << 8 | u64::from(byte)))
}

pub(crate) fn text(data: &[u8], element: &Element) -> String {
    let bytes = data.get(element.data.clone()).unwrap_or_default();
    let end = bytes.iter().position(|&byte| byte == 0).unwrap_or(bytes.len());
    crate::text::utf8(&bytes[..end]).trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voids_any_length() {
        for total in 2..600 {
            let bytes = void(total).unwrap();
            assert_eq!(bytes.len() + (total - bytes.len()), total);
            let (size, len, unknown) = read_size(&bytes, 1).unwrap();
            assert_eq!(len, bytes.len() - 1);
            assert!(!unknown);
            assert_eq!(1 + len + size, total);
        }
        assert!(void(1).is_none());
    }

    #[test]
    fn reads_ids_and_sizes() {
        assert_eq!(read_id(b"\x1A\x45\xDF\xA3", 0), Some((0x1A45_DFA3, 4)));
        assert_eq!(read_id(b"\xEC", 0), Some((0xEC, 1)));
        assert_eq!(read_size(&[0x84, 1, 2, 3, 4], 0), Some((4, 1, false)));
        assert_eq!(read_size(&[0xFF], 0), Some((127, 1, true)));
    }
}

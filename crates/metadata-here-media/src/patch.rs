//! Writes a copy of a file with some byte ranges overwritten in place.

use std::cmp::Reverse;
use std::io::{self, Write};

/// Replaces `start..end` with `head` followed by zeros, keeping the length.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Patch {
    pub(crate) start: usize,
    pub(crate) end: usize,
    pub(crate) head: Vec<u8>,
}

impl Patch {
    pub(crate) fn new(start: usize, end: usize, head: Vec<u8>) -> Self {
        Self { start, end, head }
    }

    pub(crate) fn zeroed(start: usize, end: usize) -> Self {
        Self::new(start, end, Vec::new())
    }
}

static ZEROS: [u8; 64 * 1024] = [0; 64 * 1024];

/// Streams `bytes` to `out` with every patch applied. Patches nested inside
/// an earlier one are already covered by it and skipped.
pub(crate) fn write(bytes: &[u8], mut patches: Vec<Patch>, out: &mut dyn Write) -> io::Result<()> {
    patches.sort_by_key(|p| (p.start, Reverse(p.end)));
    let mut pos = 0;
    for patch in patches {
        if patch.start < pos {
            continue;
        }
        if patch.end > bytes.len() || patch.start > patch.end || patch.head.len() > patch.end - patch.start {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "patch lies outside the file"));
        }
        out.write_all(&bytes[pos..patch.start])?;
        out.write_all(&patch.head)?;
        write_zeros(out, patch.end - patch.start - patch.head.len())?;
        pos = patch.end;
    }
    out.write_all(&bytes[pos..])
}

fn write_zeros(out: &mut dyn Write, mut len: usize) -> io::Result<()> {
    while len > 0 {
        let chunk = len.min(ZEROS.len());
        out.write_all(&ZEROS[..chunk])?;
        len -= chunk;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn applies_patches_and_skips_nested_ones() {
        let bytes = b"0123456789";
        let patches = vec![Patch::new(2, 6, b"ab".to_vec()), Patch::zeroed(3, 4), Patch::zeroed(8, 9)];
        let mut out = Vec::new();
        write(bytes, patches, &mut out).unwrap();
        assert_eq!(out, [b"01ab\0\0".as_slice(), b"67", b"\0", b"9"].concat());
    }

    #[test]
    fn rejects_patches_past_the_end() {
        let mut out = Vec::new();
        assert!(write(b"abc", vec![Patch::zeroed(1, 9)], &mut out).is_err());
    }
}

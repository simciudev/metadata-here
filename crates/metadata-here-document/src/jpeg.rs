//! Spots EXIF and XMP segments in JPEG data without decoding the image.

const EXIF: &[u8] = b"Exif\0";
const XMP: &[u8] = b"http://ns.adobe.com/xap/1.0/";
const APP1: u8 = 0xE1;
const START_OF_SCAN: u8 = 0xDA;
const END_OF_IMAGE: u8 = 0xD9;

/// How many leading bytes of an image are enough to see its metadata segments.
pub(crate) const HEADER_LIMIT: usize = 256 * 1024;

/// Returns true when the JPEG header in `bytes` carries an EXIF or XMP segment.
///
/// `bytes` may be a prefix of the image; segments cut off at the end still count.
pub(crate) fn has_metadata(bytes: &[u8]) -> bool {
    if !bytes.starts_with(&[0xFF, 0xD8]) {
        return false;
    }
    let mut pos = 2;
    while let Some(&[0xFF, marker]) = bytes.get(pos..pos + 2) {
        match marker {
            0xFF => pos += 1,
            START_OF_SCAN | END_OF_IMAGE => return false,
            0x01 | 0xD0..=0xD7 => pos += 2,
            _ => {
                let Some(&[high, low]) = bytes.get(pos + 2..pos + 4) else { return false };
                let length = usize::from(u16::from_be_bytes([high, low]));
                if length < 2 {
                    return false;
                }
                let payload = bytes.get(pos + 4..).unwrap_or_default();
                if marker == APP1 && (payload.starts_with(EXIF) || payload.starts_with(XMP)) {
                    return true;
                }
                pos += 2 + length;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn segment(marker: u8, payload: &[u8]) -> Vec<u8> {
        let length = u16::try_from(payload.len() + 2).unwrap();
        let mut out = vec![0xFF, marker];
        out.extend_from_slice(&length.to_be_bytes());
        out.extend_from_slice(payload);
        out
    }

    #[test]
    fn finds_exif_after_other_segments() {
        let mut jpeg = vec![0xFF, 0xD8];
        jpeg.extend(segment(0xE0, b"JFIF\0\x01\x01"));
        jpeg.extend(segment(APP1, b"Exif\0\0MM\0*"));
        assert!(has_metadata(&jpeg));
        assert!(has_metadata(&jpeg[..jpeg.len() - 3]));
    }

    #[test]
    fn plain_and_broken_jpegs_have_none() {
        let mut jpeg = vec![0xFF, 0xD8];
        jpeg.extend(segment(0xE0, b"JFIF\0"));
        jpeg.extend([0xFF, START_OF_SCAN, 0, 2]);
        assert!(!has_metadata(&jpeg));
        assert!(!has_metadata(&[0xFF, 0xD8, 0xFF, 0xE1, 0, 0]));
        assert!(!has_metadata(b"not a jpeg"));
    }
}

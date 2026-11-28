//! ICC color profiles, described by their profile description tag.

use metadata_here_core::Entry;

use crate::bytes::{be_u32, c_string, slice};

const MAX_TAGS: usize = 256;

pub fn entry(profile: &[u8]) -> Entry {
    match description(profile).filter(|text| !text.is_empty()) {
        Some(text) => Entry::new("ICC", "ProfileDescription", text),
        None => Entry::binary("ICC", "ProfileDescription", profile.len()),
    }
}

fn description(profile: &[u8]) -> Option<String> {
    let count = be_u32(profile, 128)? as usize;
    (0..count.min(MAX_TAGS)).find_map(|index| {
        let at = 132 + index * 12;
        if slice(profile, at, 4)? != b"desc" {
            return None;
        }
        let offset = be_u32(profile, at + 4)? as usize;
        let size = be_u32(profile, at + 8)? as usize;
        text(slice(profile, offset, size)?)
    })
}

fn text(tag: &[u8]) -> Option<String> {
    match tag.get(..4)? {
        b"desc" => {
            let length = be_u32(tag, 8)? as usize;
            let ascii = tag.get(12..)?;
            Some(c_string(&ascii[..length.min(ascii.len())]))
        }
        b"mluc" => {
            if be_u32(tag, 8)? == 0 {
                return None;
            }
            let length = be_u32(tag, 20)? as usize;
            let offset = be_u32(tag, 24)? as usize;
            let units: Vec<u16> = slice(tag, offset, length)?.chunks_exact(2).map(|pair| u16::from_be_bytes([pair[0], pair[1]])).collect();
            Some(String::from_utf16_lossy(&units).trim_end_matches('\0').to_string())
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures;
    use metadata_here_core::Category;

    #[test]
    fn reads_v2_and_v4_descriptions() {
        let entry = entry(&fixtures::icc_profile("Display P3"));
        assert_eq!(entry.value, "Display P3");
        assert_eq!(entry.category, Category::ColorProfile);
        assert_eq!(super::entry(&fixtures::icc_profile_v4("sRGB IEC61966-2.1")).value, "sRGB IEC61966-2.1");
    }

    #[test]
    fn unreadable_profiles_fall_back_to_size() {
        assert!(entry(&[0; 10]).value.starts_with("binary data"));
    }
}

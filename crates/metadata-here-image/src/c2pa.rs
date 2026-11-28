//! C2PA Content Credentials, stored as JUMBF boxes with CBOR inside.

use memchr::memmem;
use metadata_here_core::Entry;

use crate::bytes::{be_u16, slice};

const URL_LOOKBEHIND: usize = 64;
const NAME_LOOKAHEAD: usize = 96;

/// Describes a manifest store and the AI provenance claims readable in it.
///
/// The manifest's signature is not validated.
pub fn entries(jumbf: &[u8]) -> Vec<Entry> {
    let mut entries = vec![Entry::binary("C2PA", "ManifestStore", jumbf.len())];
    let generators = claim_generators(jumbf);
    if !generators.is_empty() {
        entries.push(Entry::new("C2PA", "ClaimGenerator", generators.join("; ")));
    }
    let source_types = source_types(jumbf);
    if !source_types.is_empty() {
        entries.push(Entry::new("C2PA", "DigitalSourceType", source_types.join("; ")));
    }
    entries
}

fn source_types(data: &[u8]) -> Vec<String> {
    let mut found = Vec::new();
    for hit in memmem::find_iter(data, b"digitalsourcetype/") {
        let window = hit.saturating_sub(URL_LOOKBEHIND);
        let start = memmem::rfind(&data[window..hit], b"http").map_or(hit, |at| window + at);
        let end = data[hit..].iter().position(|&b| !is_url_byte(b)).map_or(data.len(), |at| hit + at);
        push_unique(&mut found, String::from_utf8_lossy(&data[start..end]).into_owned());
    }
    found
}

fn claim_generators(data: &[u8]) -> Vec<String> {
    let mut found = Vec::new();
    for hit in memmem::find_iter(data, b"claim_generator") {
        let after = hit + b"claim_generator".len();
        let text = if data[after..].starts_with(b"_info") {
            let window = &data[after..data.len().min(after + NAME_LOOKAHEAD)];
            memmem::find(window, b"name").and_then(|at| cbor_text(data, after + at + 4))
        } else {
            cbor_text(data, after)
        };
        if let Some(text) = text.filter(|t| !t.is_empty()) {
            push_unique(&mut found, text);
        }
    }
    found
}

fn cbor_text(data: &[u8], at: usize) -> Option<String> {
    let head = *data.get(at)?;
    let (length, start) = match head {
        0x60..=0x77 => (usize::from(head - 0x60), at + 1),
        0x78 => (usize::from(*data.get(at + 1)?), at + 2),
        0x79 => (usize::from(be_u16(data, at + 1)?), at + 3),
        _ => return None,
    };
    Some(String::from_utf8_lossy(slice(data, start, length)?).into_owned())
}

fn is_url_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"-._~:/?#@!$&+,;=%".contains(&byte)
}

fn push_unique(list: &mut Vec<String>, value: String) {
    if !list.contains(&value) {
        list.push(value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures;
    use metadata_here_core::{AiVerdict, C2paStatus, assess};

    #[test]
    fn finds_generator_and_source_type() {
        let entries = entries(&fixtures::c2pa_jumbf());
        let ai = assess(&entries);
        assert_eq!(ai.c2pa, C2paStatus::Present);
        assert_eq!(ai.verdict, AiVerdict::Generated);
        let generator = entries.iter().find(|e| e.name == "ClaimGenerator").unwrap();
        assert_eq!(generator.value, "Adobe Firefly; Firefly 3");
        let source = entries.iter().find(|e| e.name == "DigitalSourceType").unwrap();
        assert_eq!(source.value, "http://cv.iptc.org/newscodes/digitalsourcetype/trainedAlgorithmicMedia");
    }

    #[test]
    fn reads_claim_generator_info_names() {
        let mut data = b"\x74claim_generator_info\x81\xa1\x64name\x67ChatGPT".to_vec();
        data.extend_from_slice(b"\x78");
        assert_eq!(claim_generators(&data), ["ChatGPT"]);
    }

    #[test]
    fn truncated_payloads_do_not_panic() {
        assert_eq!(entries(b"claim_generator\x79").len(), 1);
        assert_eq!(entries(b"claim_generator_info").len(), 1);
        assert_eq!(entries(b"digitalsourcetype/").len(), 2);
    }
}

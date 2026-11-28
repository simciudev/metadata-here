//! XMP packets and C2PA manifests embedded in media containers.

use memchr::memmem;
use metadata_here_core::Entry;

use crate::read;

const SOURCE_TYPE: &[u8] = b"digitalsourcetype/";
const CLAIM_GENERATOR: &[u8] = b"claim_generator";

/// Lists an XMP packet's properties, or the packet itself when it has none.
pub(crate) fn xmp(packet: &[u8]) -> Vec<Entry> {
    let entries = metadata_here_core::xmp::entries(packet);
    if entries.is_empty() { vec![Entry::binary("XMP", "XMP packet", packet.len())] } else { entries }
}

/// Describes a C2PA (Content Credentials) manifest store.
pub(crate) fn c2pa(manifest: &[u8]) -> Vec<Entry> {
    let mut entries = vec![Entry::binary("C2PA", "Content Credentials manifest", manifest.len())];
    let mut codes: Vec<String> = Vec::new();
    for at in memmem::find_iter(manifest, SOURCE_TYPE) {
        let code: String =
            manifest[at + SOURCE_TYPE.len()..].iter().take_while(|b| b.is_ascii_alphanumeric()).map(|&b| char::from(b)).collect();
        if !code.is_empty() && !codes.contains(&code) {
            codes.push(code);
        }
    }
    entries.extend(
        codes
            .into_iter()
            .map(|code| Entry::new("C2PA", "DigitalSourceType", format!("http://cv.iptc.org/newscodes/digitalsourcetype/{code}"))),
    );
    if let Some(generator) = claim_generator(manifest) {
        entries.push(Entry::new("C2PA", "ClaimGenerator", generator));
    }
    entries
}

fn claim_generator(manifest: &[u8]) -> Option<String> {
    memmem::find_iter(manifest, CLAIM_GENERATOR).find_map(|at| cbor_text(manifest.get(at + CLAIM_GENERATOR.len()..)?))
}

fn cbor_text(bytes: &[u8]) -> Option<String> {
    let (&head, rest) = bytes.split_first()?;
    let (len, rest) = match head {
        0x60..=0x77 => (usize::from(head - 0x60), rest),
        0x78 => (usize::from(*rest.first()?), rest.get(1..)?),
        0x79 => (usize::from(read::u16_be(rest, 0)?), rest.get(2..)?),
        _ => return None,
    };
    std::str::from_utf8(rest.get(..len)?).ok().map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_c2pa_source_type_and_generator() {
        let mut manifest = b"jumbc2pa....http://cv.iptc.org/newscodes/digitalsourcetype/trainedAlgorithmicMedia\0".to_vec();
        manifest.extend_from_slice(b"\x6fclaim_generator\x6bOpenAI Sora");
        let entries = c2pa(&manifest);
        assert!(entries.iter().any(|e| e.value.ends_with("trainedAlgorithmicMedia")));
        assert!(entries.iter().any(|e| e.name == "ClaimGenerator" && e.value == "OpenAI Sora"));
    }

    #[test]
    fn empty_xmp_is_still_reported() {
        assert_eq!(xmp(b"<x:xmpmeta/>").len(), 1);
    }
}

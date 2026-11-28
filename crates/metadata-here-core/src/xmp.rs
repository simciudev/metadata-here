//! Reads XMP packets, which images, PDFs, and media files all embed.

use std::collections::BTreeMap;

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

use crate::Entry;

/// Lists the properties of an XMP packet as entries, with `XMP-<prefix>` sources.
///
/// Repeated values of one property (`rdf:Seq`, `rdf:Bag`) are joined with "; ".
pub fn entries(packet: &[u8]) -> Vec<Entry> {
    let mut reader = Reader::from_reader(packet);
    reader.config_mut().trim_text(true);
    let mut values: BTreeMap<(String, String), Vec<String>> = BTreeMap::new();
    let mut stack: Vec<String> = Vec::new();
    let mut buf = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(element)) => {
                collect_attributes(&element, &mut values);
                stack.push(qualified_name(&element));
            }
            Ok(Event::Empty(element)) => collect_attributes(&element, &mut values),
            Ok(Event::End(_)) => {
                stack.pop();
            }
            Ok(Event::Text(text)) => {
                let Ok(text) = text.unescape() else { continue };
                if let Some(property) = stack.iter().rev().find(|name| is_property(name)) {
                    push(&mut values, property, text.into_owned());
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }

    values.into_iter().map(|((source, name), parts)| Entry::new(source, name, parts.join("; "))).collect()
}

fn collect_attributes(element: &BytesStart<'_>, values: &mut BTreeMap<(String, String), Vec<String>>) {
    for attribute in element.attributes().flatten() {
        let key = String::from_utf8_lossy(attribute.key.as_ref()).into_owned();
        if !is_property(&key) {
            continue;
        }
        if let Ok(value) = attribute.unescape_value() {
            push(values, &key, value.into_owned());
        }
    }
}

fn push(values: &mut BTreeMap<(String, String), Vec<String>>, qualified: &str, value: String) {
    if value.trim().is_empty() {
        return;
    }
    let (prefix, local) = qualified.split_once(':').unwrap_or(("", qualified));
    values.entry((format!("XMP-{prefix}"), local.to_string())).or_default().push(value);
}

fn qualified_name(element: &BytesStart<'_>) -> String {
    String::from_utf8_lossy(element.name().as_ref()).into_owned()
}

fn is_property(name: &str) -> bool {
    let Some((prefix, _)) = name.split_once(':') else { return false };
    !matches!(prefix, "rdf" | "x" | "xmlns" | "xml")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Category;

    const PACKET: &str = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
      <rdf:Description xmp:CreatorTool="Midjourney" exif:GPSLatitude="52,13.5N"
        Iptc4xmpExt:DigitalSourceType="http://cv.iptc.org/newscodes/digitalsourcetype/trainedAlgorithmicMedia">
        <dc:creator><rdf:Seq><rdf:li>Ada</rdf:li><rdf:li>Linus</rdf:li></rdf:Seq></dc:creator>
      </rdf:Description></rdf:RDF></x:xmpmeta>"#;

    #[test]
    fn reads_attributes_and_sequences() {
        let entries = entries(PACKET.as_bytes());
        let find = |name: &str| entries.iter().find(|e| e.name == name).unwrap();
        assert_eq!(find("creator").value, "Ada; Linus");
        assert_eq!(find("creator").source, "XMP-dc");
        assert_eq!(find("GPSLatitude").category, Category::Location);
        assert_eq!(find("CreatorTool").value, "Midjourney");
        assert_eq!(find("DigitalSourceType").category, Category::Ai);
    }
}

//! The document property parts: core, extended (app) and custom.

use metadata_here_core::{Category, Entry, Error, FileFormat, Result};
use quick_xml::Reader;
use quick_xml::events::Event;

use super::xml::{self, Attributes};

const CORE_FIELDS: &[(&str, Category)] = &[
    ("creator", Category::Author),
    ("lastModifiedBy", Category::Author),
    ("created", Category::Time),
    ("modified", Category::Time),
    ("lastPrinted", Category::Time),
    ("revision", Category::Time),
    ("title", Category::Description),
    ("subject", Category::Description),
    ("keywords", Category::Description),
    ("description", Category::Description),
    ("category", Category::Description),
    ("contentStatus", Category::Description),
    ("identifier", Category::Other),
    ("language", Category::Other),
    ("version", Category::Other),
];

const APP_FIELDS: &[(&str, Category)] = &[
    ("Application", Category::Software),
    ("AppVersion", Category::Software),
    ("Template", Category::Software),
    ("Company", Category::Author),
    ("Manager", Category::Author),
    ("HyperlinkBase", Category::Author),
    ("TotalTime", Category::Time),
];

/// An empty core properties part: every property is optional.
pub(crate) const CORE_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:dcterms="http://purl.org/dc/terms/" xmlns:dcmitype="http://purl.org/dc/dcmitype/" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"/>"#;

/// An empty extended properties part.
pub(crate) const APP_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/extended-properties" xmlns:vt="http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes"/>"#;

pub(crate) fn core(xml_part: &[u8], format: FileFormat) -> Result<Vec<Entry>> {
    Ok(values(xml_part, CORE_FIELDS, format)?
        .into_iter()
        .map(|(name, value, category)| Entry::new("OOXML-core", name, value).with_category(category))
        .collect())
}

pub(crate) fn app(xml_part: &[u8], format: FileFormat) -> Result<Vec<Entry>> {
    Ok(values(xml_part, APP_FIELDS, format)?
        .into_iter()
        .map(|(name, value, category)| Entry::new("OOXML-app", name, value).with_category(category))
        .collect())
}

pub(crate) fn custom(xml_part: &[u8], format: FileFormat) -> Result<Vec<Entry>> {
    let mut reader = Reader::from_reader(xml_part);
    reader.config_mut().trim_text(true);
    let mut name: Option<String> = None;
    let mut text = String::new();
    let mut entries = Vec::new();
    let mut buffer = Vec::new();
    loop {
        match reader.read_event_into(&mut buffer) {
            Ok(Event::Start(element)) | Ok(Event::Empty(element)) if xml::local_name(element.name().as_ref()) == b"property" => {
                let attributes: Attributes = element
                    .attributes()
                    .flatten()
                    .map(|attribute| (attribute.key.as_ref().to_vec(), attribute.value.as_ref().to_vec()))
                    .collect();
                name = xml::attribute(&attributes, b"name");
                text.clear();
            }
            Ok(Event::Text(value)) if name.is_some() => {
                text.push_str(value.unescape().unwrap_or_default().as_ref());
            }
            Ok(Event::End(element)) if xml::local_name(element.name().as_ref()) == b"property" => {
                if let Some(property) = name.take() {
                    entries.push(custom_entry(property, std::mem::take(&mut text)));
                }
            }
            Ok(Event::Eof) => break,
            Err(error) => return Err(Error::malformed(format, error)),
            _ => {}
        }
        buffer.clear();
    }
    Ok(entries)
}

/// A custom property is named by whoever wrote it, so its name decides its category.
fn custom_entry(name: String, value: String) -> Entry {
    let category = metadata_here_core::classify("OOXML-custom", &name);
    Entry::new("OOXML-custom", name, value).with_category(category)
}

fn values(xml_part: &[u8], fields: &[(&str, Category)], format: FileFormat) -> Result<Vec<(String, String, Category)>> {
    let mut reader = Reader::from_reader(xml_part);
    reader.config_mut().trim_text(true);
    let mut stack: Vec<String> = Vec::new();
    let mut found = Vec::new();
    let mut buffer = Vec::new();
    loop {
        match reader.read_event_into(&mut buffer) {
            Ok(Event::Start(element)) => stack.push(String::from_utf8_lossy(element.name().as_ref()).into_owned()),
            Ok(Event::End(_)) => {
                stack.pop();
            }
            Ok(Event::Text(value)) => {
                let Some(name) = stack.last() else { continue };
                let local = xml::local_name(name.as_bytes());
                let Some((_, category)) = fields.iter().find(|(field, _)| local.eq_ignore_ascii_case(field.as_bytes())) else {
                    continue;
                };
                let value = value.unescape().unwrap_or_default();
                let value = value.trim();
                if !value.is_empty() {
                    found.push((name.clone(), value.to_string(), *category));
                }
            }
            Ok(Event::Eof) => break,
            Err(error) => return Err(Error::malformed(format, error)),
            _ => {}
        }
        buffer.clear();
    }
    Ok(found)
}

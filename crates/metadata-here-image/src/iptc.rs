//! IPTC IIM records, alone or inside Photoshop image resource blocks.

use metadata_here_core::Entry;

use crate::bytes::{be_u16, be_u32, slice};

const IPTC_RESOURCE: u16 = 0x0404;
const THUMBNAIL_RESOURCES: [u16; 2] = [0x0409, 0x040C];

/// Lists the IPTC data and thumbnails inside Photoshop image resources.
pub fn photoshop_entries(resources: &[u8]) -> Vec<Entry> {
    let mut entries = Vec::new();
    let mut position = 0;
    while let Some((id, data, next)) = resource(resources, position) {
        if id == IPTC_RESOURCE {
            entries.extend(iim_entries(data));
        } else if THUMBNAIL_RESOURCES.contains(&id) {
            entries.push(Entry::binary("Photoshop", "ThumbnailImage", data.len()));
        }
        position = next;
    }
    if entries.is_empty() {
        entries.push(Entry::binary("Photoshop", "ImageResources", resources.len()));
    }
    entries
}

/// Lists IPTC IIM application records (record 2) with their common names.
pub fn iim_entries(iim: &[u8]) -> Vec<Entry> {
    let mut values: Vec<(String, Vec<String>)> = Vec::new();
    let mut position = 0;
    while let Some((record, dataset, data, next)) = dataset(iim, position) {
        position = next;
        if record != 2 || dataset == 0 {
            continue;
        }
        let name = dataset_name(dataset).map_or_else(|| format!("Dataset2:{dataset}"), str::to_string);
        let text = String::from_utf8_lossy(data).into_owned();
        match values.iter_mut().find(|(existing, _)| *existing == name) {
            Some((_, list)) => list.push(text),
            None => values.push((name, vec![text])),
        }
    }
    values.into_iter().map(|(name, list)| Entry::new("IPTC", name, list.join("; "))).collect()
}

fn resource(resources: &[u8], position: usize) -> Option<(u16, &[u8], usize)> {
    if slice(resources, position, 4)? != b"8BIM" {
        return None;
    }
    let id = be_u16(resources, position + 4)?;
    let name_length = usize::from(*resources.get(position + 6)?);
    let size_at = position + 6 + ((name_length + 2) & !1);
    let size = be_u32(resources, size_at)? as usize;
    let data = slice(resources, size_at + 4, size)?;
    Some((id, data, size_at + 4 + size + (size & 1)))
}

fn dataset(iim: &[u8], position: usize) -> Option<(u8, u8, &[u8], usize)> {
    if *iim.get(position)? != 0x1C {
        return None;
    }
    let record = *iim.get(position + 1)?;
    let dataset = *iim.get(position + 2)?;
    let size = be_u16(iim, position + 3)?;
    let (length, start) = if size & 0x8000 == 0 {
        (usize::from(size), position + 5)
    } else {
        let width = usize::from(size & 0x7FFF);
        if width > 4 {
            return None;
        }
        let length = slice(iim, position + 5, width)?.iter().fold(0usize, |acc, &b| (acc << 8) | usize::from(b));
        (length, position + 5 + width)
    };
    let data = slice(iim, start, length)?;
    Some((record, dataset, data, start + length))
}

fn dataset_name(dataset: u8) -> Option<&'static str> {
    Some(match dataset {
        5 => "ObjectName",
        7 => "EditStatus",
        10 => "Urgency",
        12 => "SubjectReference",
        15 => "Category",
        20 => "SupplementalCategories",
        22 => "FixtureIdentifier",
        25 => "Keywords",
        26 => "ContentLocationCode",
        27 => "ContentLocationName",
        30 => "ReleaseDate",
        35 => "ReleaseTime",
        40 => "SpecialInstructions",
        55 => "DateCreated",
        60 => "TimeCreated",
        62 => "DigitalCreationDate",
        63 => "DigitalCreationTime",
        65 => "OriginatingProgram",
        70 => "ProgramVersion",
        80 => "By-line",
        85 => "By-lineTitle",
        90 => "City",
        92 => "Sub-location",
        95 => "Province-State",
        100 => "Country-PrimaryLocationCode",
        101 => "Country-PrimaryLocationName",
        103 => "OriginalTransmissionReference",
        105 => "Headline",
        110 => "Credit",
        115 => "Source",
        116 => "CopyrightNotice",
        118 => "Contact",
        120 => "Caption-Abstract",
        122 => "Writer-Editor",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures;
    use metadata_here_core::Category;

    #[test]
    fn reads_iptc_inside_photoshop_resources() {
        let entries = photoshop_entries(&fixtures::photoshop_iptc());
        let find = |name: &str| entries.iter().find(|e| e.name == name).unwrap();
        assert_eq!(find("By-line").value, "Ada Lovelace");
        assert_eq!(find("By-line").category, Category::Author);
        assert_eq!(find("City").category, Category::Location);
        assert_eq!(find("Keywords").value, "travel; family");
        assert!(find("ThumbnailImage").category == Category::Thumbnail);
        assert!(entries.iter().filter(|e| e.source == "IPTC").count() >= 6);
    }

    #[test]
    fn malformed_records_stop_cleanly() {
        assert!(iim_entries(&[0x1C, 2, 80, 0xFF, 0xFF]).is_empty());
        assert!(iim_entries(&[0x1C, 2, 80, 0x80, 0x09]).is_empty());
        assert_eq!(photoshop_entries(b"8BIM\x04\x04\x00").len(), 1);
    }
}

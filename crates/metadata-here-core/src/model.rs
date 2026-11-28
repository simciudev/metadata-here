use serde::{Deserialize, Serialize};

use crate::classify;

const MAX_VALUE_CHARS: usize = 300;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    Location,
    Device,
    Author,
    Time,
    Software,
    Ai,
    Description,
    Thumbnail,
    Embedded,
    ColorProfile,
    Orientation,
    Other,
}

impl Category {
    pub const ALL: [Category; 12] = [
        Category::Location,
        Category::Device,
        Category::Author,
        Category::Time,
        Category::Software,
        Category::Ai,
        Category::Description,
        Category::Thumbnail,
        Category::Embedded,
        Category::ColorProfile,
        Category::Orientation,
        Category::Other,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Category::Location => "Location",
            Category::Device => "Device",
            Category::Author => "Author",
            Category::Time => "Timestamps",
            Category::Software => "Software",
            Category::Ai => "AI & provenance",
            Category::Description => "Description",
            Category::Thumbnail => "Thumbnails",
            Category::Embedded => "Embedded content",
            Category::ColorProfile => "Color profile",
            Category::Orientation => "Orientation",
            Category::Other => "Other",
        }
    }

    pub fn is_sensitive(self) -> bool {
        matches!(self, Category::Location | Category::Device | Category::Author | Category::Ai)
    }
}

/// A single piece of metadata found in a file, such as `EXIF:GPSLatitude`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Entry {
    pub source: String,
    pub name: String,
    pub value: String,
    pub category: Category,
}

impl Entry {
    /// Creates an entry and derives its category from the source and name.
    pub fn new(source: impl Into<String>, name: impl Into<String>, value: impl Into<String>) -> Self {
        let source = source.into();
        let name = name.into();
        let category = classify(&source, &name);
        Self { value: truncate(value.into()), source, name, category }
    }

    pub fn with_category(mut self, category: Category) -> Self {
        self.category = category;
        self
    }

    pub fn key(&self) -> String {
        format!("{}:{}", self.source, self.name)
    }

    /// Describes a binary payload without copying it into the report.
    pub fn binary(source: impl Into<String>, name: impl Into<String>, len: usize) -> Self {
        Self::new(source, name, format!("binary data, {}", human_bytes(len as u64)))
    }
}

pub fn human_bytes(len: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut value = len as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 { format!("{len} B") } else { format!("{value:.1} {}", UNITS[unit]) }
}

fn truncate(value: String) -> String {
    let trimmed = value.trim_matches(char::from(0)).trim();
    if trimmed.chars().count() <= MAX_VALUE_CHARS {
        return trimmed.to_string();
    }
    let mut out: String = trimmed.chars().take(MAX_VALUE_CHARS).collect();
    out.push('…');
    out
}

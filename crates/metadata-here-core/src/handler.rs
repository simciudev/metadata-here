use std::io::Write;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::{Category, Entry, ExternalTools, FileFormat, Result};

/// The file a handler works on: its bytes, where it lives and what it is.
pub struct Input<'a> {
    pub bytes: &'a [u8],
    pub path: &'a Path,
    pub format: FileFormat,
    pub tools: &'a ExternalTools,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SanitizeOptions {
    /// Keep embedded ICC profiles so wide-gamut images keep their colors.
    pub keep_color_profile: bool,
    /// Keep the orientation flag so photos are not shown sideways.
    pub keep_orientation: bool,
}

impl Default for SanitizeOptions {
    fn default() -> Self {
        Self { keep_color_profile: false, keep_orientation: true }
    }
}

impl SanitizeOptions {
    pub fn keeps(&self, category: Category) -> bool {
        match category {
            Category::ColorProfile => self.keep_color_profile,
            Category::Orientation => self.keep_orientation,
            _ => false,
        }
    }
}

/// What a handler reports after writing a cleaned file.
#[derive(Debug, Clone, Default)]
pub struct Sanitized {
    /// Human-readable caveats, for example metadata that could not be removed.
    pub notes: Vec<String>,
    /// Metadata the format needs to keep, such as a raw file's camera model.
    /// These land in the report's `kept` list and never make a clean partial.
    pub kept: Vec<Entry>,
}

/// One family of container formats.
///
/// Handlers never touch the network or the original file. `inspect` must be
/// side-effect free, and `sanitize` writes a complete cleaned copy to `out`.
/// The engine re-inspects that copy to verify it, so `inspect` must also be
/// able to read everything `sanitize` is expected to remove.
pub trait FormatHandler: Send + Sync {
    fn name(&self) -> &'static str;

    fn formats(&self) -> &'static [FileFormat];

    fn inspect(&self, input: &Input<'_>) -> Result<Vec<Entry>>;

    fn sanitize(&self, input: &Input<'_>, out: &mut dyn Write, options: &SanitizeOptions) -> Result<Sanitized>;
}

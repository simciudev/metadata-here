use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

use crate::{Category, Entry, Error, Result, classify};

/// Optional command-line tools that widen coverage when they are installed.
///
/// metadata never downloads them; it only uses what the person already has.
#[derive(Debug, Clone, Default)]
pub struct ExternalTools {
    pub exiftool: Option<PathBuf>,
    pub ffmpeg: Option<PathBuf>,
}

const IGNORED_EXIFTOOL_GROUPS: [&str; 6] = ["SourceFile", "System", "File", "ExifTool", "Composite", "JFIF"];
const METADATA_GROUP_PREFIXES: [&str; 16] = [
    "GPS",
    "XMP",
    "IPTC",
    "Photoshop",
    "ICC",
    "MakerNotes",
    "IFD0",
    "IFD1",
    "ExifIFD",
    "PDF",
    "ID3",
    "Vorbis",
    "ItemList",
    "UserData",
    "Keys",
    "APE",
];

impl ExternalTools {
    pub fn none() -> Self {
        Self::default()
    }

    /// Finds tools on PATH, or at `METADATA_HERE_EXIFTOOL` and `METADATA_HERE_FFMPEG`.
    pub fn discover() -> Self {
        Self { exiftool: locate("METADATA_HERE_EXIFTOOL", "exiftool"), ffmpeg: locate("METADATA_HERE_FFMPEG", "ffmpeg") }
    }

    /// Reads metadata with exiftool as an independent second reader.
    pub fn exiftool_entries(&self, path: &Path) -> Option<Result<Vec<Entry>>> {
        let exiftool = self.exiftool.as_ref()?;
        Some(run_exiftool(exiftool, path))
    }
}

fn locate(env_var: &str, binary: &str) -> Option<PathBuf> {
    env::var_os(env_var).map(PathBuf::from).filter(|p| p.is_file()).or_else(|| which::which(binary).ok())
}

fn run_exiftool(exiftool: &Path, path: &Path) -> Result<Vec<Entry>> {
    let output = Command::new(exiftool)
        .args(["-j", "-G1", "-a", "-s", "-q", "-q", "-charset", "filename=utf8"])
        .arg(path)
        .output()
        .map_err(|e| Error::External { tool: "exiftool", reason: e.to_string() })?;
    if !output.status.success() && output.stdout.is_empty() {
        return Err(Error::External { tool: "exiftool", reason: String::from_utf8_lossy(&output.stderr).trim().to_string() });
    }
    let parsed: Value = serde_json::from_slice(&output.stdout)
        .map_err(|e| Error::External { tool: "exiftool", reason: format!("unreadable output: {e}") })?;
    let Some(fields) = parsed.get(0).and_then(Value::as_object) else {
        return Ok(Vec::new());
    };
    Ok(fields
        .iter()
        .filter_map(|(key, value)| {
            let (group, tag) = key.split_once(':')?;
            let value = match value {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            is_privacy_relevant(group, tag, &value).then(|| Entry::new(group, tag, value))
        })
        .collect())
}

fn is_privacy_relevant(group: &str, tag: &str, value: &str) -> bool {
    if IGNORED_EXIFTOOL_GROUPS.contains(&group) || value.is_empty() || is_zero_date(value) {
        return false;
    }
    METADATA_GROUP_PREFIXES.iter().any(|prefix| group.starts_with(prefix)) || classify(group, tag) != Category::Other
}

fn is_zero_date(value: &str) -> bool {
    value.starts_with("0000:00:00") || value.starts_with("1904:01:01 00:00:00") || value.starts_with("1970:01:01 00:00:00")
}

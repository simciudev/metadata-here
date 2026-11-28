//! Reads the JSON files the app and the command line write, so they can be checked
//! and understood without leaving the app: a clean report (is the signature valid, does
//! the file next to it match?) or a scan export (what did these files reveal?).

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

use metadata_here::{AiVerdict, Category, CleanReport, FileInspection, Status};
use sha2::{Digest, Sha256};

/// Larger than any real report or scan; anything bigger is not one of ours.
const MAX_JSON_BYTES: u64 = 256 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignatureState {
    Valid {
        key: String,
    },
    /// The report was changed after it was signed, or the signature is malformed.
    Invalid,
    Missing,
}

/// How the file named in a report compares with the report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileMatch {
    /// The cleaned copy next to the report, byte for byte.
    CleanedCopy(PathBuf),
    /// The untouched original the report started from.
    Original(PathBuf),
    /// A file with the report's name exists but is neither.
    Differs(PathBuf),
    NotFound,
}

#[derive(Debug, Clone)]
pub struct ReportCheck {
    pub report: Box<CleanReport>,
    pub signature: SignatureState,
    pub file: FileMatch,
}

impl ReportCheck {
    /// True when nothing about the report is in doubt.
    pub fn is_sound(&self) -> bool {
        matches!(self.signature, SignatureState::Valid { .. }) && !matches!(self.file, FileMatch::Differs(_))
    }
}

#[derive(Debug, Clone)]
pub struct ScanFile {
    pub path: PathBuf,
    pub name: String,
    pub format: String,
    pub fields: usize,
    /// Sensitive categories found, with how many fields each has.
    pub findings: Vec<(Category, usize)>,
    pub ai_declared: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ScanSummary {
    pub files: Vec<ScanFile>,
}

impl ScanSummary {
    pub fn with_findings(&self) -> usize {
        self.files.iter().filter(|f| !f.findings.is_empty() || f.ai_declared).count()
    }

    pub fn unreadable(&self) -> usize {
        self.files.iter().filter(|f| f.error.is_some()).count()
    }
}

#[derive(Debug, Clone)]
pub enum Document {
    Report(ReportCheck),
    Scan(ScanSummary),
}

/// The categories that say something about a person or a place.
const SENSITIVE: [Category; 4] = [Category::Location, Category::Device, Category::Author, Category::Ai];

pub fn is_json(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("json"))
}

/// Reads `path` and works out what kind of file it is.
pub fn analyze(path: &Path) -> Result<Document, String> {
    let size = fs::metadata(path).map_err(|e| describe_io(&e))?.len();
    if size > MAX_JSON_BYTES {
        return Err("This JSON file is too large to be a metadata report".into());
    }
    let text = fs::read_to_string(path).map_err(|e| describe_io(&e))?;
    let value: serde_json::Value = serde_json::from_str(&text).map_err(|_| "This is not valid JSON".to_string())?;
    from_value(value, path)
}

fn from_value(value: serde_json::Value, path: &Path) -> Result<Document, String> {
    if value.get("removed").is_some() && value.get("input").is_some() {
        let report: CleanReport = serde_json::from_value(value).map_err(|e| format!("This looks like a report but is incomplete ({e})"))?;
        return Ok(Document::Report(check_report(report, path)));
    }
    let items = match value {
        serde_json::Value::Array(items) => items,
        single @ serde_json::Value::Object(_) => vec![single],
        _ => return Err("This JSON is neither a report nor a scan export".into()),
    };
    let files: Vec<ScanFile> = items.into_iter().filter_map(scan_file).collect();
    if files.is_empty() {
        return Err("This JSON is neither a report nor a scan export".into());
    }
    Ok(Document::Scan(ScanSummary { files }))
}

fn scan_file(item: serde_json::Value) -> Option<ScanFile> {
    if item.get("entries").is_some() {
        let inspection: FileInspection = serde_json::from_value(item).ok()?;
        return Some(summarize(&inspection));
    }
    // `metadata inspect --json` writes `{ "path": ..., "error": ... }` for files it could not read.
    let path = PathBuf::from(item.get("path")?.as_str()?);
    let error = item.get("error")?.as_str()?.to_string();
    Some(ScanFile {
        name: file_name(&path),
        path,
        format: String::new(),
        fields: 0,
        findings: Vec::new(),
        ai_declared: false,
        error: Some(error),
    })
}

pub fn summarize(inspection: &FileInspection) -> ScanFile {
    let findings = SENSITIVE
        .into_iter()
        .filter_map(|category| {
            let count = inspection.entries.iter().filter(|e| e.category == category).count();
            (count > 0).then_some((category, count))
        })
        .collect();
    ScanFile {
        name: file_name(&inspection.path),
        path: inspection.path.clone(),
        format: inspection.format.name().to_string(),
        fields: inspection.entries.len(),
        findings,
        ai_declared: inspection.ai.verdict != AiVerdict::NotDeclared,
        error: None,
    }
}

fn check_report(report: CleanReport, report_path: &Path) -> ReportCheck {
    let signature = match (&report.signature, report.verify_signature()) {
        (None, _) => SignatureState::Missing,
        (Some(signature), Ok(true)) => SignatureState::Valid { key: signature.public_key.clone() },
        _ => SignatureState::Invalid,
    };
    let file = locate_file(&report, report_path.parent().unwrap_or(Path::new("")));
    ReportCheck { report: Box::new(report), signature, file }
}

/// Looks for the report's output file beside the report and compares its hash.
fn locate_file(report: &CleanReport, folder: &Path) -> FileMatch {
    let candidate = folder.join(&report.output.name);
    if !candidate.is_file() {
        return FileMatch::NotFound;
    }
    match sha256_of(&candidate) {
        Ok(hash) if hash == report.output.sha256 => FileMatch::CleanedCopy(candidate),
        Ok(hash) if hash == report.input.sha256 => FileMatch::Original(candidate),
        _ => FileMatch::Differs(candidate),
    }
}

pub fn sha256_of(path: &Path) -> io::Result<String> {
    let mut hasher = Sha256::new();
    io::copy(&mut File::open(path)?, &mut hasher)?;
    Ok(hex::encode(hasher.finalize()))
}

/// The JSON the scan export button writes: the same array `metadata inspect --json` prints.
pub fn scan_json(inspections: &[&FileInspection]) -> String {
    serde_json::to_string_pretty(inspections).expect("inspections serialize")
}

pub fn status_label(status: Status) -> &'static str {
    match status {
        Status::Passed => "Passed",
        Status::Partial => "Partial",
    }
}

fn file_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.display().to_string())
}

fn describe_io(error: &io::Error) -> String {
    match error.kind() {
        io::ErrorKind::NotFound => "The file is no longer there".into(),
        io::ErrorKind::PermissionDenied => "No permission to read the file".into(),
        kind => format!("Could not read the file ({kind})"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use metadata_here::{AiAssessment, C2paStatus, Entry, FileDigest, FileFormat, ReportSigner, Verification};

    fn report_for(output: &[u8], input: &[u8]) -> CleanReport {
        let digest = |name: &str, bytes: &[u8]| FileDigest {
            name: name.into(),
            size: bytes.len() as u64,
            sha256: hex::encode(Sha256::digest(bytes)),
        };
        CleanReport {
            id: uuid::Uuid::nil(),
            created_at: chrono::DateTime::<chrono::Utc>::UNIX_EPOCH,
            engine_version: "test".into(),
            format: FileFormat::Jpeg,
            status: Status::Passed,
            input: digest("a.jpg", input),
            output: digest("a.clean.jpg", output),
            removed: vec![Entry::new("EXIF", "GPSLatitude", "52")],
            remaining: vec![],
            kept: vec![],
            ai: AiAssessment { verdict: AiVerdict::NotDeclared, c2pa: C2paStatus::Absent, signals: vec![] },
            verification: Verification { readers: vec!["test".into()] },
            notes: vec![],
            signature: None,
        }
    }

    fn write_report(dir: &Path, report: &CleanReport) -> PathBuf {
        let path = dir.join("a.clean.jpg.report.json");
        fs::write(&path, report.to_json()).unwrap();
        path
    }

    #[test]
    fn a_signed_report_next_to_its_file_is_sound() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("a.clean.jpg"), b"cleaned").unwrap();
        let mut report = report_for(b"cleaned", b"original");
        ReportSigner::from_seed([3; 32]).sign(&mut report);
        let Document::Report(check) = analyze(&write_report(dir.path(), &report)).unwrap() else { panic!("not a report") };
        assert!(matches!(check.signature, SignatureState::Valid { .. }));
        assert!(matches!(check.file, FileMatch::CleanedCopy(_)));
        assert!(check.is_sound());
    }

    #[test]
    fn a_changed_report_or_file_is_flagged() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("a.clean.jpg"), b"edited later").unwrap();
        let mut report = report_for(b"cleaned", b"original");
        ReportSigner::from_seed([3; 32]).sign(&mut report);
        let mut text = report.to_json();
        text = text.replace("GPSLatitude", "Nothing");
        let path = dir.path().join("r.json");
        fs::write(&path, text).unwrap();
        let Document::Report(check) = analyze(&path).unwrap() else { panic!("not a report") };
        assert_eq!(check.signature, SignatureState::Invalid);
        assert!(matches!(check.file, FileMatch::Differs(_)));
        assert!(!check.is_sound());
    }

    #[test]
    fn unsigned_reports_and_missing_files_are_said_plainly() {
        let dir = tempfile::tempdir().unwrap();
        let report = report_for(b"cleaned", b"original");
        let Document::Report(check) = analyze(&write_report(dir.path(), &report)).unwrap() else { panic!("not a report") };
        assert_eq!(check.signature, SignatureState::Missing);
        assert_eq!(check.file, FileMatch::NotFound);
    }

    #[test]
    fn the_original_is_recognised_by_its_hash() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("a.clean.jpg"), b"original").unwrap();
        let report = report_for(b"cleaned", b"original");
        let Document::Report(check) = analyze(&write_report(dir.path(), &report)).unwrap() else { panic!("not a report") };
        assert!(matches!(check.file, FileMatch::Original(_)));
    }

    #[test]
    fn scan_exports_and_cli_output_are_summarised() {
        let dir = tempfile::tempdir().unwrap();
        let entries = vec![Entry::new("EXIF", "GPSLatitude", "52.1"), Entry::new("EXIF", "Make", "Canon")];
        let inspection = FileInspection {
            path: "C:/p/b.jpg".into(),
            format: FileFormat::Jpeg,
            size: 3,
            sha256: "00".into(),
            ai: metadata_here::assess(&entries),
            entries,
            readers: vec!["test".into()],
        };
        let mut scan = scan_json(&[&inspection]);
        // `metadata inspect --json` also lists files it could not read, as `{ path, error }`.
        scan = scan.replacen('[', r#"[{"path":"C:/p/a.txt","error":"Unsupported file type"},"#, 1);
        let path = dir.path().join("scan.json");
        fs::write(&path, scan).unwrap();
        let Document::Scan(summary) = analyze(&path).unwrap() else { panic!("not a scan") };
        assert_eq!(summary.files.len(), 2);
        assert_eq!(summary.unreadable(), 1);
        assert_eq!(summary.with_findings(), 1);
        let found = &summary.files[1];
        assert_eq!((found.name.as_str(), found.fields), ("b.jpg", 2));
        assert_eq!(found.findings, vec![(Category::Location, 1), (Category::Device, 1)]);
    }

    #[test]
    fn other_json_is_refused_with_a_reason() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("package.json");
        fs::write(&path, r#"{"name":"x"}"#).unwrap();
        assert!(analyze(&path).is_err());
        fs::write(&path, "not json").unwrap();
        assert_eq!(analyze(&path).unwrap_err(), "This is not valid JSON");
    }

    #[test]
    fn json_is_recognised_by_extension() {
        assert!(is_json(Path::new("a.JSON")));
        assert!(!is_json(Path::new("a.jpg")));
    }
}

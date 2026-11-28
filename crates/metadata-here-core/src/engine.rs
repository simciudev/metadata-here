use std::collections::HashSet;
use std::fs;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use chrono::Utc;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;
use walkdir::WalkDir;

use crate::source::MappedFile;
use crate::{
    AiAssessment, CleanReport, Entry, Error, ExternalTools, FileDigest, FileFormat, FormatHandler, Input, ReportSigner, Result,
    SanitizeOptions, Status, Verification, assess,
};

const TEMP_SUFFIX: &str = ".metadata-here-tmp";

/// Routes files to format handlers and runs inspect, clean and verify.
///
/// An engine is cheap to share: wrap it in an `Arc` and call it from any thread.
pub struct Engine {
    handlers: Vec<Arc<dyn FormatHandler>>,
    tools: ExternalTools,
    signer: Option<ReportSigner>,
}

#[derive(Default)]
pub struct EngineBuilder {
    handlers: Vec<Arc<dyn FormatHandler>>,
    tools: ExternalTools,
    signer: Option<ReportSigner>,
}

impl EngineBuilder {
    pub fn handler(mut self, handler: Arc<dyn FormatHandler>) -> Self {
        self.handlers.push(handler);
        self
    }

    pub fn handlers(mut self, handlers: impl IntoIterator<Item = Arc<dyn FormatHandler>>) -> Self {
        self.handlers.extend(handlers);
        self
    }

    pub fn tools(mut self, tools: ExternalTools) -> Self {
        self.tools = tools;
        self
    }

    pub fn signer(mut self, signer: ReportSigner) -> Self {
        self.signer = Some(signer);
        self
    }

    pub fn build(self) -> Engine {
        Engine { handlers: self.handlers, tools: self.tools, signer: self.signer }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileInspection {
    pub path: PathBuf,
    pub format: FileFormat,
    pub size: u64,
    pub sha256: String,
    pub entries: Vec<Entry>,
    pub ai: AiAssessment,
    pub readers: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputTarget {
    /// Writes `photo.<suffix>.jpg` next to `photo.jpg`.
    Beside { suffix: String },
    /// Atomically replaces the original after verification succeeds.
    InPlace,
    /// Writes cleaned copies with their original names into a folder.
    Directory(PathBuf),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CleanOptions {
    pub output: OutputTarget,
    pub sanitize: SanitizeOptions,
    pub sign: bool,
}

impl Default for CleanOptions {
    fn default() -> Self {
        Self { output: OutputTarget::Beside { suffix: "clean".into() }, sanitize: SanitizeOptions::default(), sign: true }
    }
}

impl Engine {
    pub fn builder() -> EngineBuilder {
        EngineBuilder::default()
    }

    pub fn tools(&self) -> &ExternalTools {
        &self.tools
    }

    pub fn public_key(&self) -> Option<String> {
        self.signer.as_ref().map(ReportSigner::public_key)
    }

    pub fn supported_formats(&self) -> Vec<FileFormat> {
        FileFormat::ALL.into_iter().filter(|f| self.handler_for(*f).is_ok()).collect()
    }

    pub fn inspect(&self, path: &Path) -> Result<FileInspection> {
        let source = MappedFile::open(path)?;
        let bytes = source.bytes();
        let format = FileFormat::sniff(bytes).ok_or(Error::Unsupported)?;
        let handler = self.handler_for(format)?;
        let input = Input { bytes, path, format, tools: &self.tools };
        let (entries, readers) = self.read_entries(handler, &input)?;
        Ok(FileInspection {
            path: path.to_path_buf(),
            format,
            size: bytes.len() as u64,
            sha256: sha256_hex(bytes),
            ai: assess(&entries),
            entries,
            readers,
        })
    }

    /// Writes a cleaned copy, verifies it with a second read and returns a report.
    ///
    /// Nothing is written to the destination unless the cleaned copy parses as
    /// the same format, so a failed clean never leaves a broken file behind.
    pub fn clean(&self, path: &Path, options: &CleanOptions) -> Result<CleanReport> {
        let source = MappedFile::open(path)?;
        let bytes = source.bytes();
        let format = FileFormat::sniff(bytes).ok_or(Error::Unsupported)?;
        let handler = self.handler_for(format)?;
        let input = Input { bytes, path, format, tools: &self.tools };
        let (before, _) = self.read_entries(handler, &input)?;

        let destination = destination(path, &options.output)?;
        let directory = destination.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
        let mut temp = tempfile::Builder::new().prefix(".metadata-here-").suffix(TEMP_SUFFIX).tempfile_in(directory)?;
        let sanitized = {
            let mut writer = BufWriter::new(temp.as_file_mut());
            let sanitized = handler.sanitize(&input, &mut writer, &options.sanitize)?;
            writer.flush()?;
            sanitized
        };
        temp.as_file().sync_all()?;

        let cleaned = MappedFile::open(temp.path())?;
        let cleaned_bytes = cleaned.bytes();
        if FileFormat::sniff(cleaned_bytes) != Some(format) {
            return Err(Error::Verification(format!("the cleaned copy is no longer a valid {format} file")));
        }
        let cleaned_input = Input { bytes: cleaned_bytes, path: temp.path(), format, tools: &self.tools };
        let (after, readers) = self.read_entries(handler, &cleaned_input).map_err(|e| Error::Verification(e.to_string()))?;

        let output_digest =
            FileDigest { name: file_name(&destination), size: cleaned_bytes.len() as u64, sha256: sha256_hex(cleaned_bytes) };
        let input_digest = FileDigest { name: file_name(path), size: bytes.len() as u64, sha256: sha256_hex(bytes) };
        drop(cleaned);
        drop(source);

        let remaining_keys: HashSet<String> = after.iter().map(normalized_key).collect();
        let ai = assess(&before);
        let removed: Vec<Entry> = before.into_iter().filter(|e| !remaining_keys.contains(&normalized_key(e))).collect();
        let declared: HashSet<String> = sanitized.kept.iter().map(normalized_key).collect();
        let keep = |entry: &Entry| options.sanitize.keeps(entry.category) || declared.contains(&normalized_key(entry));
        let (mut kept, remaining): (Vec<Entry>, Vec<Entry>) = after.into_iter().partition(|e| keep(e));
        let undeclared: Vec<Entry> = sanitized.kept.into_iter().filter(|e| !kept.contains(e)).collect();
        kept.extend(undeclared);

        temp.persist(&destination).map_err(|e| e.error)?;

        let mut report = CleanReport {
            id: Uuid::new_v4(),
            created_at: Utc::now(),
            engine_version: env!("CARGO_PKG_VERSION").into(),
            format,
            status: if remaining.is_empty() { Status::Passed } else { Status::Partial },
            input: input_digest,
            output: output_digest,
            removed,
            remaining,
            kept,
            ai,
            verification: Verification { readers },
            notes: sanitized.notes,
            signature: None,
        };
        if let (true, Some(signer)) = (options.sign, &self.signer) {
            signer.sign(&mut report);
        }
        Ok(report)
    }

    /// Inspects many files in parallel; `on_result` fires as each one finishes.
    pub fn inspect_all<F>(&self, paths: &[PathBuf], on_result: F) -> Vec<(PathBuf, Result<FileInspection>)>
    where
        F: Fn(&Path, &Result<FileInspection>) + Sync,
    {
        paths
            .par_iter()
            .map(|path| {
                let result = self.inspect(path);
                on_result(path, &result);
                (path.clone(), result)
            })
            .collect()
    }

    /// Cleans many files in parallel; `on_result` fires as each one finishes.
    pub fn clean_all<F>(&self, paths: &[PathBuf], options: &CleanOptions, on_result: F) -> Vec<(PathBuf, Result<CleanReport>)>
    where
        F: Fn(&Path, &Result<CleanReport>) + Sync,
    {
        paths
            .par_iter()
            .map(|path| {
                let result = self.clean(path, options);
                on_result(path, &result);
                (path.clone(), result)
            })
            .collect()
    }

    fn handler_for(&self, format: FileFormat) -> Result<&dyn FormatHandler> {
        self.handlers.iter().find(|h| h.formats().contains(&format)).map(|h| h.as_ref()).ok_or(Error::Unsupported)
    }

    fn read_entries(&self, handler: &dyn FormatHandler, input: &Input<'_>) -> Result<(Vec<Entry>, Vec<String>)> {
        let mut entries = handler.inspect(input)?;
        let mut readers = vec![format!("metadata/{}", handler.name())];
        if let Some(Ok(extra)) = self.tools.exiftool_entries(input.path) {
            readers.push("exiftool".into());
            let known: HashSet<String> = entries.iter().map(|e| normalized_name(&e.name)).collect();
            entries.extend(extra.into_iter().filter(|e| !known.contains(&normalized_name(&e.name))));
        }
        Ok((entries, readers))
    }
}

/// Expands folders into the supported files inside them, keeping input order.
pub fn expand_paths(inputs: &[PathBuf]) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    let mut files = Vec::new();
    for input in inputs {
        if input.is_dir() {
            let found = WalkDir::new(input)
                .follow_links(false)
                .sort_by_file_name()
                .into_iter()
                .filter_map(|e| e.ok())
                .filter(|e| e.file_type().is_file())
                .map(|e| e.into_path())
                .filter(|p| FileFormat::from_extension(p).is_some() && !is_temp_file(p));
            files.extend(found.filter(|p| seen.insert(p.clone())));
        } else if seen.insert(input.clone()) {
            files.push(input.clone());
        }
    }
    files
}

fn is_temp_file(path: &Path) -> bool {
    path.to_string_lossy().ends_with(TEMP_SUFFIX)
}

fn destination(path: &Path, target: &OutputTarget) -> Result<PathBuf> {
    let parent = path.parent().unwrap_or(Path::new(""));
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let extension = path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    match target {
        OutputTarget::InPlace => Ok(path.to_path_buf()),
        OutputTarget::Beside { suffix } => Ok(unique_path(parent, &format!("{stem}.{suffix}"), &extension)),
        OutputTarget::Directory(dir) => {
            fs::create_dir_all(dir)?;
            Ok(unique_path(dir, &stem, &extension))
        }
    }
}

fn unique_path(dir: &Path, stem: &str, extension: &str) -> PathBuf {
    let first = dir.join(format!("{stem}{extension}"));
    if !first.exists() {
        return first;
    }
    (2..).map(|n| dir.join(format!("{stem} ({n}){extension}"))).find(|candidate| !candidate.exists()).expect("an unused file name exists")
}

fn file_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn normalized_key(entry: &Entry) -> String {
    format!("{}:{}", entry.source.to_ascii_lowercase(), normalized_name(&entry.name))
}

fn normalized_name(name: &str) -> String {
    name.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Category, Sanitized};

    struct FakeText;

    impl FormatHandler for FakeText {
        fn name(&self) -> &'static str {
            "fake"
        }

        fn formats(&self) -> &'static [FileFormat] {
            &[FileFormat::Pdf]
        }

        fn inspect(&self, input: &Input<'_>) -> Result<Vec<Entry>> {
            let text = String::from_utf8_lossy(input.bytes);
            Ok(text.lines().skip(1).filter_map(|line| line.split_once('=')).map(|(k, v)| Entry::new("FAKE", k, v)).collect())
        }

        fn sanitize(&self, input: &Input<'_>, out: &mut dyn Write, _: &SanitizeOptions) -> Result<Sanitized> {
            let text = String::from_utf8_lossy(input.bytes);
            for line in text.lines().filter(|l| !l.starts_with("Author") && !l.starts_with("GPS")) {
                writeln!(out, "{line}")?;
            }
            Ok(Sanitized::default())
        }
    }

    fn engine() -> Engine {
        Engine::builder().handler(Arc::new(FakeText)).signer(ReportSigner::from_seed([1; 32])).build()
    }

    #[test]
    fn clean_writes_a_verified_signed_copy_beside_the_original() {
        let dir = tempfile::tempdir().unwrap();
        let original = dir.path().join("doc.pdf");
        fs::write(&original, "%PDF-1.7\nAuthor=Ada\nGPSLatitude=52\nTitle=Plan\n").unwrap();

        let report = engine().clean(&original, &CleanOptions::default()).unwrap();

        let cleaned = dir.path().join("doc.clean.pdf");
        assert_eq!(fs::read_to_string(&cleaned).unwrap(), "%PDF-1.7\nTitle=Plan\n");
        assert_eq!(report.status, Status::Partial);
        assert_eq!(report.removed.len(), 2);
        assert_eq!(report.remaining[0].category, Category::Description);
        assert!(report.verify_signature().unwrap());
        assert!(fs::read_to_string(&original).unwrap().contains("Author"));
    }

    #[test]
    fn in_place_replaces_the_original_and_names_do_not_collide() {
        let dir = tempfile::tempdir().unwrap();
        let original = dir.path().join("doc.pdf");
        fs::write(&original, "%PDF-1.7\nAuthor=Ada\n").unwrap();
        fs::write(dir.path().join("doc.clean.pdf"), "taken").unwrap();

        let beside = engine().clean(&original, &CleanOptions::default()).unwrap();
        assert_eq!(beside.output.name, "doc.clean (2).pdf");

        let options = CleanOptions { output: OutputTarget::InPlace, ..CleanOptions::default() };
        let report = engine().clean(&original, &options).unwrap();
        assert_eq!(report.status, Status::Passed);
        assert_eq!(fs::read_to_string(&original).unwrap(), "%PDF-1.7\n");
    }

    #[test]
    fn unsupported_files_are_rejected_without_output() {
        let dir = tempfile::tempdir().unwrap();
        let original = dir.path().join("notes.txt");
        fs::write(&original, "hello").unwrap();
        assert!(matches!(engine().clean(&original, &CleanOptions::default()), Err(Error::Unsupported)));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn expand_paths_walks_folders_for_supported_files() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("sub")).unwrap();
        fs::write(dir.path().join("sub/a.jpg"), "x").unwrap();
        fs::write(dir.path().join("sub/b.txt"), "x").unwrap();
        let found = expand_paths(&[dir.path().to_path_buf()]);
        assert_eq!(found, vec![dir.path().join("sub/a.jpg")]);
    }
}

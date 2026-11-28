//! Engine work that runs off the UI thread and reports back as [`Event`]s.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};

use crate::analysis::{self, Document};
use flume::Sender;
use metadata_here::{CleanOptions, CleanReport, Engine, Error, FileInspection, OutputTarget, expand_paths};

/// Everything that reaches the window from background work or other launches.
#[derive(Debug)]
pub enum Event {
    /// Folders were expanded into these files.
    Expanded(Vec<PathBuf>),
    Inspected {
        path: PathBuf,
        result: Result<FileInspection, String>,
    },
    Cleaned {
        path: PathBuf,
        result: Result<Box<CleanOutcome>, String>,
    },
    /// A later launch handed over these paths.
    Opened(Vec<PathBuf>),
    /// A JSON file was read and analyzed.
    Analyzed {
        path: PathBuf,
        result: Result<Box<Document>, String>,
    },
    /// The context menu setting changed to this value, or failed to.
    ContextMenu(Result<bool, String>),
}

/// A finished clean: the report, where the copy went and whether its signature checks out.
#[derive(Debug, Clone)]
pub struct CleanOutcome {
    pub report: CleanReport,
    pub output: PathBuf,
    pub verified: bool,
    /// Where the untouched original was kept, when replacing it with a backup.
    pub backup: Option<PathBuf>,
}

impl CleanOutcome {
    pub fn new(original: &Path, report: CleanReport, target: &OutputTarget, backup: Option<PathBuf>) -> Self {
        let output = match target {
            OutputTarget::InPlace => original.to_path_buf(),
            OutputTarget::Beside { .. } => original.with_file_name(&report.output.name),
            OutputTarget::Directory(dir) => dir.join(&report.output.name),
        };
        let verified = report.verify_signature().unwrap_or(false);
        Self { report, output, verified, backup }
    }
}

pub fn expand(inputs: &[PathBuf], events: &Sender<Event>) {
    let _ = events.send(Event::Expanded(expand_paths(inputs)));
}

/// Inspects in parallel, sending each result as soon as it is ready.
pub fn inspect(engine: &Engine, paths: &[PathBuf], events: &Sender<Event>) {
    engine.inspect_all(paths, |path, result| {
        let result = result.as_ref().cloned().map_err(describe);
        let _ = events.send(Event::Inspected { path: path.to_path_buf(), result });
    });
}

/// Reads a JSON file off the UI thread.
pub fn analyze(path: &Path, events: &Sender<Event>) {
    let result = analysis::analyze(path).map(Box::new);
    let _ = events.send(Event::Analyzed { path: path.to_path_buf(), result });
}

/// Cleans in parallel, sending each outcome as soon as it is ready.
///
/// With `backup` and an in-place clean, each original is first copied to
/// `name.original.ext`; a file whose backup cannot be written is left untouched and reported.
pub fn clean(engine: &Engine, paths: &[PathBuf], options: &CleanOptions, backup: bool, events: &Sender<Event>) {
    let mut backups: HashMap<PathBuf, PathBuf> = HashMap::new();
    let mut ready: Vec<PathBuf> = Vec::new();
    for path in paths {
        if backup && options.output == OutputTarget::InPlace {
            match back_up(path) {
                Ok(copy) => {
                    backups.insert(path.clone(), copy);
                }
                Err(error) => {
                    let reason = format!("The original was not replaced: no backup could be written ({})", describe(&Error::Io(error)));
                    let _ = events.send(Event::Cleaned { path: path.clone(), result: Err(reason) });
                    continue;
                }
            }
        }
        ready.push(path.clone());
    }
    engine.clean_all(&ready, options, |path, result| {
        let kept = backups.get(path).cloned();
        let result = match result {
            Ok(report) => Ok(Box::new(CleanOutcome::new(path, report.clone(), &options.output, kept))),
            Err(error) => {
                // Nothing was replaced, so the backup would only be clutter.
                if let Some(copy) = &kept {
                    let _ = std::fs::remove_file(copy);
                }
                Err(describe(error))
            }
        };
        let _ = events.send(Event::Cleaned { path: path.to_path_buf(), result });
    });
}

/// Copies `path` to `name.original.ext` beside it, numbering the copy if that name is taken.
pub fn back_up(path: &Path) -> io::Result<PathBuf> {
    let copy = backup_path(path);
    std::fs::copy(path, &copy)?;
    Ok(copy)
}

fn backup_path(path: &Path) -> PathBuf {
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let extension = path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let mut candidate = path.with_file_name(format!("{stem}.original{extension}"));
    let mut number = 2;
    while candidate.exists() {
        candidate = path.with_file_name(format!("{stem}.original-{number}{extension}"));
        number += 1;
    }
    candidate
}

/// A short, sentence-case reason suitable for a list row.
///
/// Operating-system errors arrive in the system language, so they become an
/// English sentence that names the same problem.
pub fn describe(error: &Error) -> String {
    match error {
        Error::Unsupported => "Unsupported file type".to_string(),
        Error::Io(cause) => match cause.kind() {
            io::ErrorKind::PermissionDenied => "No permission to read the file or write its cleaned copy".to_string(),
            io::ErrorKind::NotFound => "The file is no longer there".to_string(),
            kind => format!("Could not read or write the file ({kind})"),
        },
        other => sentence(&other.to_string()),
    }
}

fn sentence(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map(|first| first.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backups_sit_beside_the_original_and_never_overwrite() {
        let dir = tempfile::tempdir().unwrap();
        let original = dir.path().join("a.jpg");
        std::fs::write(&original, b"one").unwrap();
        let first = back_up(&original).unwrap();
        assert_eq!(first, dir.path().join("a.original.jpg"));
        std::fs::write(&original, b"two").unwrap();
        let second = back_up(&original).unwrap();
        assert_eq!(second, dir.path().join("a.original-2.jpg"));
        assert_eq!(std::fs::read(&first).unwrap(), b"one");
        assert_eq!(std::fs::read(&second).unwrap(), b"two");
    }

    #[test]
    fn errors_read_as_sentences() {
        assert_eq!(describe(&Error::Unsupported), "Unsupported file type");
        let denied = Error::Io(std::io::Error::new(io::ErrorKind::PermissionDenied, "odmowa dostępu"));
        assert_eq!(describe(&denied), "No permission to read the file or write its cleaned copy");
        let missing = Error::Io(std::io::Error::new(io::ErrorKind::NotFound, "missing"));
        assert_eq!(describe(&missing), "The file is no longer there");
        assert_eq!(describe(&Error::Encrypted(metadata_here::FileFormat::Pdf)), "PDF file is encrypted or password protected");
    }
}

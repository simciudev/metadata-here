//! The file list as plain data, independent of the UI toolkit.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use metadata_here::{AiVerdict, Category, FileInspection, Status};

use crate::pipeline::CleanOutcome;

/// The categories shown as chips in the list.
pub const CHIP_CATEGORIES: [Category; 4] = [Category::Location, Category::Device, Category::Author, Category::Ai];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowState {
    Inspecting,
    Ready,
    Cleaning,
    Cleaned,
    Failed(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Neutral,
    Positive,
    Warning,
    Negative,
}

#[derive(Debug, Clone)]
pub struct Row {
    pub path: PathBuf,
    pub name: String,
    pub state: RowState,
    pub inspection: Option<FileInspection>,
    pub outcome: Option<CleanOutcome>,
}

impl Row {
    fn new(path: PathBuf) -> Self {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.display().to_string());
        Self { path, name, state: RowState::Inspecting, inspection: None, outcome: None }
    }

    pub fn field_count(&self) -> Option<usize> {
        self.inspection.as_ref().map(|i| i.entries.len())
    }

    /// Sensitive categories found in the file, in display order.
    pub fn findings(&self) -> Vec<Category> {
        let Some(inspection) = &self.inspection else { return Vec::new() };
        CHIP_CATEGORIES
            .into_iter()
            .filter(|category| {
                inspection.entries.iter().any(|e| e.category == *category)
                    || (*category == Category::Ai && inspection.ai.verdict != AiVerdict::NotDeclared)
            })
            .collect()
    }

    pub fn is_busy(&self) -> bool {
        matches!(self.state, RowState::Inspecting | RowState::Cleaning)
    }

    pub fn can_clean(&self) -> bool {
        self.inspection.is_some() && !self.is_busy()
    }

    pub fn status(&self) -> (String, Tone) {
        match &self.state {
            RowState::Inspecting => ("Inspecting…".into(), Tone::Neutral),
            RowState::Ready => ("Ready".into(), Tone::Neutral),
            RowState::Cleaning => ("Cleaning…".into(), Tone::Neutral),
            RowState::Failed(_) => ("Failed".into(), Tone::Negative),
            RowState::Cleaned => match self.outcome.as_ref().map(|o| o.report.status) {
                Some(Status::Passed) => ("Passed".into(), Tone::Positive),
                _ => ("Partial".into(), Tone::Warning),
            },
        }
    }
}

/// Which files the list shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Filter {
    #[default]
    All,
    /// Files carrying location, device, author or AI fields.
    Sensitive,
    Cleaned,
    Failed,
}

impl Filter {
    pub const ALL: [Filter; 4] = [Filter::All, Filter::Sensitive, Filter::Cleaned, Filter::Failed];

    pub fn label(self) -> &'static str {
        match self {
            Filter::All => "All",
            Filter::Sensitive => "Sensitive",
            Filter::Cleaned => "Cleaned",
            Filter::Failed => "Failed",
        }
    }

    pub fn matches(self, row: &Row) -> bool {
        match self {
            Filter::All => true,
            Filter::Sensitive => !row.findings().is_empty(),
            Filter::Cleaned => row.state == RowState::Cleaned,
            Filter::Failed => matches!(row.state, RowState::Failed(_)),
        }
    }
}

/// How a click changes the selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    Replace,
    Toggle,
    Extend,
}

#[derive(Debug, Default)]
pub struct FileList {
    rows: Vec<Row>,
    index: HashMap<PathBuf, usize>,
    selected: HashSet<PathBuf>,
    anchor: Option<usize>,
    active: Option<PathBuf>,
}

impl FileList {
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    pub fn index_of(&self, path: &Path) -> Option<usize> {
        self.index.get(path).copied()
    }

    pub fn row(&self, path: &Path) -> Option<&Row> {
        self.index.get(path).map(|&ix| &self.rows[ix])
    }

    /// Adds paths not already listed and returns them, ready to inspect.
    pub fn add(&mut self, paths: Vec<PathBuf>) -> Vec<PathBuf> {
        let mut added = Vec::new();
        for path in paths {
            if self.index.contains_key(&path) {
                continue;
            }
            self.index.insert(path.clone(), self.rows.len());
            self.rows.push(Row::new(path.clone()));
            added.push(path);
        }
        if self.active.is_none()
            && let Some(first) = added.first()
        {
            self.pick(self.index[first], Pick::Replace);
        }
        added
    }

    pub fn apply_inspection(&mut self, path: &Path, result: Result<FileInspection, String>) {
        let Some(row) = self.row_mut(path) else { return };
        match result {
            Ok(inspection) => {
                row.inspection = Some(inspection);
                row.state = RowState::Ready;
            }
            Err(reason) => row.state = RowState::Failed(reason),
        }
    }

    /// Marks the cleanable rows among `paths` as cleaning and returns them.
    pub fn begin_clean(&mut self, paths: &[PathBuf]) -> Vec<PathBuf> {
        let mut started = Vec::new();
        for path in paths {
            let Some(row) = self.row_mut(path) else { continue };
            if !row.can_clean() {
                continue;
            }
            row.state = RowState::Cleaning;
            row.outcome = None;
            started.push(path.clone());
        }
        started
    }

    pub fn apply_clean(&mut self, path: &Path, result: Result<CleanOutcome, String>) {
        let Some(row) = self.row_mut(path) else { return };
        match result {
            Ok(outcome) => {
                row.outcome = Some(outcome);
                row.state = RowState::Cleaned;
            }
            Err(reason) => row.state = RowState::Failed(reason),
        }
    }

    pub fn pick(&mut self, ix: usize, pick: Pick) {
        let Some(row) = self.rows.get(ix) else { return };
        let path = row.path.clone();
        match pick {
            Pick::Replace => {
                self.selected.clear();
                self.selected.insert(path.clone());
                self.anchor = Some(ix);
            }
            Pick::Toggle => {
                if !self.selected.remove(&path) {
                    self.selected.insert(path.clone());
                }
                self.anchor = Some(ix);
            }
            Pick::Extend => {
                let anchor = self.anchor.unwrap_or(ix).min(self.rows.len() - 1);
                self.selected = self.rows[anchor.min(ix)..=anchor.max(ix)].iter().map(|r| r.path.clone()).collect();
            }
        }
        self.active = Some(path);
    }

    pub fn select_all(&mut self) {
        self.selected = self.rows.iter().map(|r| r.path.clone()).collect();
    }

    /// Selects exactly the listed rows among `paths` and shows the first of them.
    pub fn select_paths(&mut self, paths: &[PathBuf]) {
        let wanted: HashSet<&PathBuf> = paths.iter().collect();
        self.selected = self.rows.iter().filter(|r| wanted.contains(&r.path)).map(|r| r.path.clone()).collect();
        self.anchor = None;
        self.active = self.rows.iter().find(|r| self.selected.contains(&r.path)).map(|r| r.path.clone());
    }

    /// The listed files at or under `folder`, in list order.
    pub fn paths_under(&self, folder: &Path) -> Vec<PathBuf> {
        self.rows.iter().filter(|r| r.path.starts_with(folder)).map(|r| r.path.clone()).collect()
    }

    pub fn is_selected(&self, path: &Path) -> bool {
        self.selected.contains(path)
    }

    pub fn selection_len(&self) -> usize {
        self.selected.len()
    }

    /// Selected paths in list order.
    pub fn selected_paths(&self) -> Vec<PathBuf> {
        self.rows.iter().filter(|r| self.selected.contains(&r.path)).map(|r| r.path.clone()).collect()
    }

    pub fn all_paths(&self) -> Vec<PathBuf> {
        self.rows.iter().map(|r| r.path.clone()).collect()
    }

    /// The row shown in the detail pane.
    pub fn active(&self) -> Option<&Row> {
        self.active.as_deref().filter(|p| self.selected.contains(*p)).and_then(|p| self.row(p))
    }

    pub fn cleanable_count(&self, paths: &[PathBuf]) -> usize {
        paths.iter().filter(|p| self.row(p).is_some_and(Row::can_clean)).count()
    }

    pub fn remove_selected(&mut self) {
        let selected = std::mem::take(&mut self.selected);
        self.rows.retain(|r| !selected.contains(&r.path));
        self.reindex();
        self.anchor = None;
        self.active = None;
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn busy_count(&self) -> usize {
        self.rows.iter().filter(|r| r.is_busy()).count()
    }

    fn row_mut(&mut self, path: &Path) -> Option<&mut Row> {
        self.index.get(path).map(|&ix| &mut self.rows[ix])
    }

    fn reindex(&mut self) {
        self.index = self.rows.iter().enumerate().map(|(ix, r)| (r.path.clone(), ix)).collect();
    }
}

/// A compact size for list rows and headers.
pub fn human_size(len: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut value = len as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 { format!("{len} B") } else { format!("{value:.1} {}", UNITS[unit]) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use metadata_here::{AiAssessment, C2paStatus, Entry, FileFormat};

    fn inspection(path: &str, entries: Vec<Entry>) -> FileInspection {
        FileInspection {
            path: path.into(),
            format: FileFormat::Jpeg,
            size: 10,
            sha256: String::new(),
            ai: metadata_here::assess(&entries),
            entries,
            readers: vec!["metadata/test".into()],
        }
    }

    fn list(names: &[&str]) -> FileList {
        let mut list = FileList::default();
        list.add(names.iter().map(PathBuf::from).collect());
        list
    }

    #[test]
    fn adding_skips_duplicates_and_selects_the_first_file() {
        let mut files = list(&["a.jpg", "b.jpg"]);
        assert_eq!(files.add(vec!["b.jpg".into(), "c.jpg".into()]), vec![PathBuf::from("c.jpg")]);
        assert_eq!(files.rows().len(), 3);
        assert_eq!(files.active().map(|r| r.name.as_str()), Some("a.jpg"));
        assert_eq!(files.rows()[2].state, RowState::Inspecting);
    }

    #[test]
    fn inspection_results_fill_rows_and_findings() {
        let mut files = list(&["a.jpg", "b.jpg"]);
        let entries = vec![Entry::new("EXIF", "GPSLatitude", "52.1"), Entry::new("EXIF", "Make", "Canon")];
        files.apply_inspection(Path::new("a.jpg"), Ok(inspection("a.jpg", entries)));
        files.apply_inspection(Path::new("b.jpg"), Err("Unsupported file type".into()));
        files.apply_inspection(Path::new("gone.jpg"), Err("ignored".into()));

        let a = files.row(Path::new("a.jpg")).unwrap();
        assert_eq!(a.state, RowState::Ready);
        assert_eq!(a.field_count(), Some(2));
        assert_eq!(a.findings(), vec![Category::Location, Category::Device]);
        assert_eq!(files.row(Path::new("b.jpg")).unwrap().status(), ("Failed".into(), Tone::Negative));
    }

    #[test]
    fn ai_verdict_alone_shows_the_ai_chip() {
        let mut files = list(&["a.png"]);
        let mut found = inspection("a.png", vec![]);
        found.ai = AiAssessment { verdict: AiVerdict::Generated, c2pa: C2paStatus::Absent, signals: vec![] };
        files.apply_inspection(Path::new("a.png"), Ok(found));
        assert_eq!(files.rows()[0].findings(), vec![Category::Ai]);
    }

    #[test]
    fn only_inspected_idle_rows_start_cleaning() {
        let mut files = list(&["a.jpg", "b.jpg"]);
        files.apply_inspection(Path::new("a.jpg"), Ok(inspection("a.jpg", vec![])));
        let started = files.begin_clean(&files.all_paths());
        assert_eq!(started, vec![PathBuf::from("a.jpg")]);
        assert!(files.begin_clean(&started).is_empty());
        assert_eq!(files.busy_count(), 2);

        files.apply_clean(Path::new("a.jpg"), Err("Disk full".into()));
        assert_eq!(files.rows()[0].state, RowState::Failed("Disk full".into()));
        assert!(files.rows()[0].can_clean());
    }

    #[test]
    fn selection_supports_toggle_extend_and_removal() {
        let mut files = list(&["a", "b", "c", "d"]);
        files.pick(1, Pick::Replace);
        files.pick(3, Pick::Extend);
        assert_eq!(files.selected_paths(), vec![PathBuf::from("b"), PathBuf::from("c"), PathBuf::from("d")]);
        files.pick(2, Pick::Toggle);
        assert_eq!(files.selection_len(), 2);
        assert!(files.active().is_none());

        files.remove_selected();
        assert_eq!(files.all_paths(), vec![PathBuf::from("a"), PathBuf::from("c")]);
        assert_eq!(files.selection_len(), 0);
        files.apply_inspection(Path::new("c"), Err("x".into()));
        assert_eq!(files.rows()[1].state, RowState::Failed("x".into()));
    }

    #[test]
    fn folders_select_the_files_under_them() {
        let mut files = list(&["root/a.jpg", "root/sub/b.jpg", "other/c.jpg"]);
        let under = files.paths_under(Path::new("root"));
        assert_eq!(under, vec![PathBuf::from("root/a.jpg"), PathBuf::from("root/sub/b.jpg")]);
        files.select_paths(&under);
        assert_eq!(files.selection_len(), 2);
        assert_eq!(files.active().map(|r| r.name.as_str()), Some("a.jpg"));
        files.select_paths(&[PathBuf::from("missing.jpg")]);
        assert_eq!(files.selection_len(), 0);
        assert!(files.active().is_none());
    }

    #[test]
    fn select_all_and_clear() {
        let mut files = list(&["a", "b"]);
        files.select_all();
        assert_eq!(files.selection_len(), 2);
        files.clear();
        assert!(files.is_empty());
    }
}

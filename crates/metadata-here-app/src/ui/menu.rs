//! The right-click menu on the file list, and the file actions it shares with the
//! buttons and shortcuts: open, show in folder, copy the path, export a scan.

use std::path::{Path, PathBuf};

use gpui::{AnyElement, ClipboardItem, Context, Div, MouseButton, Pixels, Point, SharedString, Stateful, Window, div, prelude::*, px};

use super::motion;
use super::theme::*;
use super::workspace::{CleanScope, Workspace, plural};
use crate::analysis;

const MENU_WIDTH: f32 = 236.;
const ITEM_HEIGHT: f32 = 32.;
const RULE_HEIGHT: f32 = 9.;
/// Keeps the menu this far from the window edge when it has to move to fit.
const EDGE: f32 = 8.;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuTarget {
    File(PathBuf),
    Folder(PathBuf),
}

#[derive(Debug, Clone)]
pub struct RowMenu {
    pub position: Point<Pixels>,
    pub target: MenuTarget,
    /// Distinguishes one opening from the next so the popover animates each time.
    pub generation: usize,
}

/// What one line of the menu does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Entry {
    Open,
    Reveal,
    CopyPath,
    Rule,
    ExportScan,
    Clean,
    Remove,
}

impl Workspace {
    /// Shows the menu at `position` (window coordinates). Right-clicking a file that is
    /// not selected selects it first, as the file manager does.
    pub(super) fn open_row_menu(&mut self, target: MenuTarget, position: Point<Pixels>, cx: &mut Context<Self>) {
        if let MenuTarget::File(path) = &target
            && !self.files.is_selected(path)
            && let Some(ix) = self.files.index_of(path)
        {
            self.files.pick(ix, crate::state::Pick::Replace);
        }
        self.settings_open = false;
        self.menu_generation += 1;
        self.row_menu = Some(RowMenu { position, target, generation: self.menu_generation });
        cx.notify();
    }

    pub(super) fn close_row_menu(&mut self, cx: &mut Context<Self>) {
        if self.row_menu.take().is_some() {
            cx.notify();
        }
    }

    fn entries(&self, target: &MenuTarget) -> Vec<Entry> {
        match target {
            MenuTarget::File(_) => {
                vec![Entry::Open, Entry::Reveal, Entry::CopyPath, Entry::Rule, Entry::ExportScan, Entry::Clean, Entry::Rule, Entry::Remove]
            }
            MenuTarget::Folder(_) => vec![Entry::Reveal, Entry::CopyPath, Entry::Rule, Entry::Clean, Entry::Remove],
        }
    }

    fn entry_label(&self, entry: Entry, target: &MenuTarget) -> SharedString {
        let selected = self.files.selection_len();
        match (entry, target) {
            (Entry::Open, _) => "Open".into(),
            (Entry::Reveal, _) => if cfg!(target_os = "macos") { "Show in Finder" } else { "Show in folder" }.into(),
            (Entry::CopyPath, _) => "Copy path".into(),
            (Entry::ExportScan, _) if selected > 1 => format!("Export scan of {selected} files…").into(),
            (Entry::ExportScan, _) => "Export scan…".into(),
            (Entry::Clean, MenuTarget::File(_)) if selected > 1 => format!("Clean {selected} files…").into(),
            (Entry::Clean, MenuTarget::File(_)) => "Clean…".into(),
            (Entry::Clean, MenuTarget::Folder(_)) => "Clean files in folder…".into(),
            (Entry::Remove, MenuTarget::File(_)) if selected > 1 => format!("Remove {selected} from list").into(),
            (Entry::Remove, MenuTarget::File(_)) => "Remove from list".into(),
            (Entry::Remove, MenuTarget::Folder(_)) => "Remove folder from list".into(),
            (Entry::Rule, _) => SharedString::default(),
        }
    }

    fn entry_enabled(&self, entry: Entry, target: &MenuTarget) -> bool {
        match (entry, target) {
            (Entry::ExportScan, _) => self.files.selected_paths().iter().any(|p| self.files.row(p).is_some_and(|r| r.inspection.is_some())),
            (Entry::Clean, MenuTarget::File(_)) => self.files.cleanable_count(&self.files.selected_paths()) > 0,
            (Entry::Clean, MenuTarget::Folder(folder)) => self.files.cleanable_count(&self.files.paths_under(folder)) > 0,
            _ => true,
        }
    }

    fn run_entry(&mut self, entry: Entry, target: MenuTarget, cx: &mut Context<Self>) {
        self.row_menu = None;
        let path = match &target {
            MenuTarget::File(path) | MenuTarget::Folder(path) => path.clone(),
        };
        match entry {
            Entry::Open => self.open_path(&path, cx),
            Entry::Reveal => cx.reveal_path(&path),
            Entry::CopyPath => self.copy_path(&path, cx),
            Entry::ExportScan => self.export_scan(self.files.selected_paths(), cx),
            Entry::Clean => {
                if let MenuTarget::Folder(folder) = &target {
                    let under = self.files.paths_under(folder);
                    self.files.select_paths(&under);
                }
                self.open_clean(CleanScope::Selected, cx);
            }
            Entry::Remove => match &target {
                MenuTarget::File(_) => self.remove_selected(cx),
                MenuTarget::Folder(folder) => self.remove_folder(folder, cx),
            },
            Entry::Rule => {}
        }
        cx.notify();
    }

    /// Hands the file to the system's default app for it.
    pub(super) fn open_path(&mut self, path: &Path, cx: &mut Context<Self>) {
        if path.exists() {
            cx.open_with_system(path);
        } else {
            self.notice = Some("The file is no longer there".into());
        }
    }

    pub(super) fn copy_path(&mut self, path: &Path, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(path.display().to_string()));
        self.notice = Some("Path copied".into());
    }

    fn remove_folder(&mut self, folder: &Path, cx: &mut Context<Self>) {
        let under = self.files.paths_under(folder);
        self.files.select_paths(&under);
        self.files.remove_selected();
        self.roots.retain(|root| !root.starts_with(folder));
        self.collapsed.retain(|path| !path.starts_with(folder));
        cx.notify();
    }

    /// The file the keyboard acts on: the one shown in the detail pane.
    pub(super) fn active_path(&self) -> Option<PathBuf> {
        self.files.active().map(|row| row.path.clone())
    }

    pub(super) fn open_active(&mut self, cx: &mut Context<Self>) {
        if let Some(path) = self.active_path() {
            self.open_path(&path, cx);
            cx.notify();
        }
    }

    pub(super) fn reveal_active(&mut self, cx: &mut Context<Self>) {
        if let Some(path) = self.active_path() {
            cx.reveal_path(&path);
        }
    }

    pub(super) fn copy_active_path(&mut self, cx: &mut Context<Self>) {
        if let Some(path) = self.active_path() {
            self.copy_path(&path, cx);
            cx.notify();
        }
    }

    pub(super) fn clean_selected_from_keyboard(&mut self, cx: &mut Context<Self>) {
        if self.files.cleanable_count(&self.files.selected_paths()) > 0 {
            self.open_clean(CleanScope::Selected, cx);
        }
    }

    pub(super) fn export_active_scan(&mut self, cx: &mut Context<Self>) {
        self.export_scan(self.files.selected_paths(), cx);
    }

    /// Asks where to write what `paths` revealed, as the JSON `metadata inspect --json` prints.
    pub(super) fn export_scan(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let inspections: Vec<_> = paths.iter().filter_map(|p| self.files.row(p)).filter_map(|row| row.inspection.clone()).collect();
        if inspections.is_empty() {
            self.notice = Some("Nothing to export yet: the files are still being read".into());
            cx.notify();
            return;
        }
        let (directory, name) = match inspections.as_slice() {
            [only] => (
                only.path.parent().map(Path::to_path_buf).unwrap_or_default(),
                format!("{}.scan.json", only.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()),
            ),
            many => (many[0].path.parent().map(Path::to_path_buf).unwrap_or_default(), "metadata-here-scan.json".to_string()),
        };
        let picked = cx.prompt_for_new_path(&directory, Some(&name));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = picked.await else { return };
            let json = analysis::scan_json(&inspections.iter().collect::<Vec<_>>());
            let count = inspections.len();
            let written = cx.background_executor().spawn(async move { std::fs::write(&path, json).map(|()| path) }).await;
            let _ = this.update(cx, |workspace, cx| {
                workspace.notice = Some(
                    match written {
                        Ok(path) => format!("Scan of {count} {} saved to {}", plural(count, "file", "files"), path.display()),
                        Err(error) => format!("Could not save the scan: {error}"),
                    }
                    .into(),
                );
                cx.notify();
            });
        })
        .detach();
    }

    /// The menu and the invisible layer that closes it when anything else is clicked.
    pub(super) fn render_row_menu(&self, menu: &RowMenu, window: &Window, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let entries = self.entries(&menu.target);
        let height = entries.iter().map(|e| if *e == Entry::Rule { RULE_HEIGHT } else { ITEM_HEIGHT }).sum::<f32>() + 2. * f32::from(SP_1);
        let viewport = window.viewport_size();
        let left = f32::from(menu.position.x).min(f32::from(viewport.width) - MENU_WIDTH - EDGE).max(EDGE);
        let top = f32::from(menu.position.y).min(f32::from(viewport.height) - height - EDGE).max(EDGE);

        let mut panel = div()
            .id("row-menu")
            .absolute()
            .left(px(left))
            .w(px(MENU_WIDTH))
            .flex()
            .flex_col()
            .p(SP_1)
            .rounded(RADIUS_ITEM)
            .border_1()
            .border_color(theme.border_strong)
            .bg(theme.raised)
            .shadow_lg()
            .occlude();
        for (ix, entry) in entries.into_iter().enumerate() {
            if entry == Entry::Rule {
                panel = panel.child(div().h(px(1.)).my(SP_1).mx(SP_1).bg(theme.border));
                continue;
            }
            let enabled = self.entry_enabled(entry, &menu.target);
            let target = menu.target.clone();
            let item = menu_item(("row-menu-item", ix), self.entry_label(entry, &menu.target), enabled, theme);
            panel = panel.child(
                item.when(enabled, |item| item.on_click(cx.listener(move |this, _, _, cx| this.run_entry(entry, target.clone(), cx)))),
            );
        }

        let close = |this: &mut Self, _: &gpui::MouseDownEvent, _: &mut Window, cx: &mut Context<Self>| this.close_row_menu(cx);
        div()
            .id("row-menu-layer")
            .absolute()
            .top(px(0.))
            .left(px(0.))
            .size_full()
            .occlude()
            .on_mouse_down(MouseButton::Left, cx.listener(close))
            .on_mouse_down(MouseButton::Right, cx.listener(close))
            .child(motion::popover(panel, SharedString::from(format!("row-menu-{}", menu.generation)), px(top)))
            .into_any_element()
    }
}

fn menu_item(id: impl Into<gpui::ElementId>, label: SharedString, enabled: bool, theme: &Theme) -> Stateful<Div> {
    let hover = theme.hover;
    let chip = theme.chip;
    div()
        .id(id)
        .flex()
        .items_center()
        .h(px(ITEM_HEIGHT))
        .px(SP_3)
        .rounded(RADIUS_SMALL)
        .text_size(TEXT_BODY)
        .whitespace_nowrap()
        .when(enabled, |item| item.cursor_pointer().text_color(theme.foreground).hover(move |s| s.bg(hover)).active(move |s| s.bg(chip)))
        .when(!enabled, |item| item.text_color(theme.text_faint))
        .child(label)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_fits_a_small_window() {
        // Seven lines and two rules: the tallest menu must stay under the window's minimum height.
        let tallest = 6. * ITEM_HEIGHT + 2. * RULE_HEIGHT + 2. * f32::from(SP_1);
        assert!(tallest + 2. * EDGE < 520.);
    }
}

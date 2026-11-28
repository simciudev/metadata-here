use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use flume::{Receiver, Sender};
use gpui::{
    Bounds, ClickEvent, Context, ExternalPaths, FocusHandle, FontWeight, ListAlignment, ListState, Modifiers, PathPromptOptions, Pixels,
    SharedString, Window, WindowControlArea, div, prelude::*, px,
};
use metadata_here::{CleanOptions, Engine, OutputTarget, SanitizeOptions};

use super::controls::{ButtonKind, badge, button, card, card_footer, choice, heading, icon_button, mark, meta_text, switch};
use super::dither::{Dither, Field};
use super::documents::{Analyzed, split_json};
use super::menu::RowMenu;
use super::motion;
use super::theme::*;
use crate::integration;
use crate::pipeline::{self, Event};
use crate::settings::{self, Settings};
use crate::state::{FileList, Filter, Pick};
use crate::tree::{self, Item};
use crate::{
    AddFiles, CleanSelected, CloseSettings, CopyPath, ExportScan, OpenSelected, RemoveSelected, RevealSelected, SaveReport, SelectAll,
    SelectNext, SelectPrevious,
};

/// Events arriving within one frame are applied together.
const BATCH_INTERVAL: Duration = Duration::from_millis(16);
pub const KEY_CONTEXT: &str = "Workspace";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutputChoice {
    Beside,
    Replace,
    Folder(PathBuf),
}

/// Which files the clean dialog is about to clean.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CleanScope {
    Selected,
    All,
}

impl From<settings::Output> for OutputChoice {
    fn from(output: settings::Output) -> Self {
        match output {
            settings::Output::Beside => OutputChoice::Beside,
            settings::Output::Replace => OutputChoice::Replace,
            settings::Output::Folder(dir) => OutputChoice::Folder(dir),
        }
    }
}

impl From<&OutputChoice> for settings::Output {
    fn from(choice: &OutputChoice) -> Self {
        match choice {
            OutputChoice::Beside => settings::Output::Beside,
            OutputChoice::Replace => settings::Output::Replace,
            OutputChoice::Folder(dir) => settings::Output::Folder(dir.clone()),
        }
    }
}

#[derive(Debug, Default)]
pub struct ContextMenuSetting {
    pub enabled: bool,
    pub busy: bool,
    pub error: Option<String>,
}

pub struct Workspace {
    pub(super) engine: Arc<Engine>,
    pub(super) files: FileList,
    pub(super) events: Sender<Event>,
    pub(super) focus: FocusHandle,
    /// The file tree's list. Rows have their own heights, so a folder's rows can grow
    /// open and shrink closed while everything below moves with them.
    pub(super) list: ListState,
    /// The tree as drawn this frame, and how much of each row is revealed (0..1).
    pub(super) shown: RefCell<Vec<Item>>,
    pub(super) reveal: RefCell<Vec<f32>>,
    pub(super) output: OutputChoice,
    pub(super) keep_color_profile: bool,
    pub(super) keep_orientation: bool,
    /// With "replace the original": keep a copy of it as `name.original.ext`.
    pub(super) keep_backup: bool,
    settings_path: Option<PathBuf>,
    pub(super) row_menu: Option<RowMenu>,
    pub(super) menu_generation: usize,
    /// JSON files dropped on the app and what they turned out to be.
    pub(super) documents: Vec<Analyzed>,
    pub(super) settings_open: bool,
    pub(super) context_menu: ContextMenuSetting,
    pub(super) notice: Option<SharedString>,
    pub(super) copied: Option<String>,
    /// Folders the user added; their files are shown as a tree under them.
    pub(super) roots: Vec<PathBuf>,
    pub(super) collapsed: HashSet<PathBuf>,
    /// Where on the scrollbar thumb the pointer took hold, while it is dragged.
    pub(super) scroll_grab: Rc<Cell<Option<Pixels>>>,
    pub(super) clean_dialog: Option<CleanScope>,
    pub(super) filter: Filter,
    // Motion bookkeeping for the list (see `motion`): when each folder last opened,
    // which are still fading closed, when each chevron turned, and the last filter switch.
    pub(super) opened: HashMap<PathBuf, Instant>,
    pub(super) closing: HashSet<PathBuf>,
    pub(super) toggled: HashMap<PathBuf, Instant>,
    pub(super) filter_from: Filter,
    pub(super) filter_changed: Option<Instant>,
    pub(super) filter_generation: usize,
    /// Where each filter tab was laid out last frame, so the active background can slide.
    pub(super) tab_bounds: Rc<RefCell<Vec<Bounds<Pixels>>>>,
    /// When rows and added folders first appeared, so they grow in rather than pop in.
    pub(super) arrived: HashMap<PathBuf, Instant>,
    pub(super) root_arrived: HashMap<PathBuf, Instant>,
}

impl Workspace {
    pub fn new(
        engine: Arc<Engine>,
        events: (Sender<Event>, Receiver<Event>),
        initial: Vec<PathBuf>,
        notice: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (sender, receiver) = events;
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(first) = receiver.recv_async().await {
                let batch: Vec<Event> = std::iter::once(first).chain(receiver.try_iter()).collect();
                if this.update_in(cx, |workspace, window, cx| workspace.apply(batch, window, cx)).is_err() {
                    break;
                }
                cx.background_executor().timer(BATCH_INTERVAL).await;
            }
        })
        .detach();

        let settings_path = Settings::default_path();
        let saved = settings_path.as_deref().map(Settings::load).unwrap_or_default();
        let focus = cx.focus_handle();
        focus.focus(window);
        let mut workspace = Self {
            engine,
            files: FileList::default(),
            events: sender,
            focus,
            list: ListState::new(0, ListAlignment::Top, px(240.)).measure_all(),
            shown: RefCell::default(),
            reveal: RefCell::default(),
            output: saved.output.clone().into(),
            keep_color_profile: saved.keep_color_profile,
            keep_orientation: saved.keep_orientation,
            keep_backup: saved.keep_backup,
            settings_path,
            row_menu: None,
            menu_generation: 0,
            documents: Vec::new(),
            settings_open: false,
            context_menu: ContextMenuSetting { enabled: integration::is_registered(), ..Default::default() },
            notice: notice.map(Into::into),
            copied: None,
            roots: Vec::new(),
            collapsed: HashSet::new(),
            scroll_grab: Rc::default(),
            clean_dialog: None,
            filter: Filter::All,
            opened: HashMap::new(),
            closing: HashSet::new(),
            toggled: HashMap::new(),
            filter_from: Filter::All,
            filter_changed: None,
            filter_generation: 0,
            tab_bounds: Rc::default(),
            arrived: HashMap::new(),
            root_arrived: HashMap::new(),
        };
        if !initial.is_empty() {
            workspace.add_paths(initial, cx);
        }
        workspace
    }

    fn apply(&mut self, batch: Vec<Event>, window: &mut Window, cx: &mut Context<Self>) {
        for event in batch {
            match event {
                Event::Expanded(paths) => {
                    let added = self.files.add(paths);
                    // Note when each new row arrived, so the list can grow it in.
                    let now = Instant::now();
                    self.arrived.retain(|_, at| motion::running(*at, motion::ARRIVE));
                    self.root_arrived.retain(|_, at| motion::running(*at, motion::ARRIVE));
                    for path in &added {
                        self.arrived.insert(path.clone(), now);
                        if let Some(root) = self.roots.iter().find(|root| path.starts_with(root)) {
                            self.root_arrived.entry(root.clone()).or_insert(now);
                        }
                    }
                    self.inspect(added, cx);
                }
                Event::Inspected { path, result } => self.files.apply_inspection(&path, result),
                Event::Cleaned { path, result } => self.files.apply_clean(&path, result.map(|outcome| *outcome)),
                analyzed @ Event::Analyzed { .. } => {
                    window.activate_window();
                    self.apply_analysis(analyzed);
                }
                Event::Opened(paths) => {
                    window.activate_window();
                    cx.activate(true);
                    self.add_paths(paths, cx);
                }
                Event::ContextMenu(result) => {
                    self.context_menu.busy = false;
                    match result {
                        Ok(enabled) => {
                            self.context_menu.enabled = enabled;
                            self.context_menu.error = None;
                        }
                        Err(reason) => self.context_menu.error = Some(reason),
                    }
                }
            }
        }
        cx.notify();
    }

    pub fn add_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        if paths.is_empty() {
            return;
        }
        // Reports and scan exports are checked, not cleaned.
        let (documents, paths) = split_json(paths);
        for path in documents {
            let events = self.events.clone();
            cx.background_spawn(async move { pipeline::analyze(&path, &events) }).detach();
        }
        if paths.is_empty() {
            return;
        }
        for path in &paths {
            if path.is_dir() && !self.roots.contains(path) {
                self.roots.push(path.clone());
            }
        }
        let events = self.events.clone();
        cx.background_spawn(async move { pipeline::expand(&paths, &events) }).detach();
    }

    fn inspect(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        if paths.is_empty() {
            return;
        }
        let engine = self.engine.clone();
        let events = self.events.clone();
        cx.background_spawn(async move { pipeline::inspect(&engine, &paths, &events) }).detach();
    }

    pub(super) fn clean(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let started = self.files.begin_clean(&paths);
        if started.is_empty() {
            return;
        }
        let options = self.clean_options();
        let backup = self.keep_backup;
        let engine = self.engine.clone();
        let events = self.events.clone();
        self.notice = None;
        cx.background_spawn(async move { pipeline::clean(&engine, &started, &options, backup, &events) }).detach();
        cx.notify();
    }

    /// Remembers the choices that should outlive this window.
    pub(super) fn save_settings(&self) {
        let Some(path) = &self.settings_path else { return };
        let settings = Settings {
            output: (&self.output).into(),
            keep_backup: self.keep_backup,
            keep_color_profile: self.keep_color_profile,
            keep_orientation: self.keep_orientation,
        };
        if let Err(error) = settings.save(path) {
            eprintln!("metadata-here: could not save settings: {error}");
        }
    }

    fn clean_options(&self) -> CleanOptions {
        let output = match &self.output {
            OutputChoice::Beside => OutputTarget::Beside { suffix: "clean".into() },
            OutputChoice::Replace => OutputTarget::InPlace,
            OutputChoice::Folder(dir) => OutputTarget::Directory(dir.clone()),
        };
        let sanitize = SanitizeOptions { keep_color_profile: self.keep_color_profile, keep_orientation: self.keep_orientation };
        CleanOptions { output, sanitize, sign: true }
    }

    pub(super) fn prompt_for_files(&mut self, cx: &mut Context<Self>) {
        self.prompt_for_paths(true, false, cx);
    }

    pub(super) fn prompt_for_directories(&mut self, cx: &mut Context<Self>) {
        self.prompt_for_paths(false, true, cx);
    }

    /// One native picker per kind: Windows shows either files or folders, never both.
    fn prompt_for_paths(&mut self, files: bool, directories: bool, cx: &mut Context<Self>) {
        let options = PathPromptOptions { files, directories, multiple: true, prompt: Some("Add".into()) };
        let picked = cx.prompt_for_paths(options);
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let _ = this.update(cx, |workspace, cx| workspace.add_paths(paths, cx));
        })
        .detach();
    }

    fn prompt_for_folder(&mut self, cx: &mut Context<Self>) {
        let options =
            PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some("Save cleaned copies here".into()) };
        let picked = cx.prompt_for_paths(options);
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(mut paths))) = picked.await else { return };
            let Some(folder) = paths.pop() else { return };
            let _ = this.update(cx, |workspace, cx| {
                workspace.output = OutputChoice::Folder(folder);
                workspace.save_settings();
                cx.notify();
            });
        })
        .detach();
    }

    fn toggle_context_menu(&mut self, cx: &mut Context<Self>) {
        if self.context_menu.busy {
            return;
        }
        self.context_menu.busy = true;
        let enable = !self.context_menu.enabled;
        let events = self.events.clone();
        cx.background_spawn(async move {
            let result = if enable { integration::register() } else { integration::unregister() };
            let _ = events.send(Event::ContextMenu(result.map(|()| enable).map_err(|e| e.to_string())));
        })
        .detach();
        cx.notify();
    }

    pub(super) fn click_row(&mut self, ix: usize, modifiers: Modifiers, cx: &mut Context<Self>) {
        let pick = if modifiers.shift {
            Pick::Extend
        } else if modifiers.secondary() {
            Pick::Toggle
        } else {
            Pick::Replace
        };
        self.files.pick(ix, pick);
        self.copied = None;
        cx.notify();
    }

    /// The list as it is drawn: folders and the files under them, in tree order.
    pub(super) fn items(&self) -> Vec<Item> {
        // A folder that is closing stays open until its rows have faded out.
        let shown: HashSet<PathBuf> = self.collapsed.difference(&self.closing).cloned().collect();
        let filter = self.filter;
        tree::flatten(self.files.rows(), &self.roots, &shown, |row| filter.matches(row))
    }

    /// The tree as it will be once motion settles: what the keyboard moves through.
    fn settled_items(&self) -> Vec<Item> {
        let filter = self.filter;
        tree::flatten(self.files.rows(), &self.roots, &self.collapsed, |row| filter.matches(row))
    }

    pub(super) fn set_filter(&mut self, filter: Filter, cx: &mut Context<Self>) {
        if filter == self.filter {
            return;
        }
        self.filter_from = self.filter;
        self.filter = filter;
        self.filter_changed = Some(Instant::now());
        self.filter_generation += 1;
        cx.notify();
    }

    /// Opens every folder when any is closed, otherwise closes them all.
    pub(super) fn toggle_all_folders(&mut self, cx: &mut Context<Self>) {
        let opening: Vec<PathBuf> = if self.collapsed.is_empty() { Vec::new() } else { self.collapsed.iter().cloned().collect() };
        if opening.is_empty() {
            for folder in tree::folders(self.files.rows(), &self.roots) {
                self.close_folder(folder, cx);
            }
        } else {
            for folder in opening {
                self.open_folder(folder);
            }
        }
        cx.notify();
    }

    pub(super) fn toggle_folder(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if self.collapsed.contains(&path) {
            self.open_folder(path);
        } else {
            self.close_folder(path, cx);
        }
        cx.notify();
    }

    fn open_folder(&mut self, path: PathBuf) {
        let now = Instant::now();
        self.collapsed.remove(&path);
        self.closing.remove(&path);
        self.opened.insert(path.clone(), now);
        self.toggled.insert(path, now);
    }

    /// Marks the folder closed at once (the chevron turns), but keeps its rows on screen
    /// until they have faded out.
    fn close_folder(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let now = Instant::now();
        self.opened.remove(&path);
        self.toggled.insert(path.clone(), now);
        if !self.collapsed.insert(path.clone()) {
            return;
        }
        if motion::reduced() {
            return;
        }
        self.closing.insert(path.clone());
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(motion::FOLD_CLOSE).await;
            let _ = this.update(cx, |workspace, cx| {
                workspace.closing.remove(&path);
                cx.notify();
            });
        })
        .detach();
    }

    /// Up and down follow the tree as drawn, skipping folders.
    fn step(&mut self, forward: bool, cx: &mut Context<Self>) {
        let files: Vec<(usize, usize)> = self
            .settled_items()
            .iter()
            .enumerate()
            .filter_map(|(shown, item)| match item {
                Item::File { row, .. } => Some((shown, *row)),
                Item::Folder { .. } => None,
            })
            .collect();
        if files.is_empty() {
            return;
        }
        let current = self
            .files
            .active()
            .and_then(|row| self.files.index_of(&row.path))
            .and_then(|row| files.iter().position(|(_, candidate)| *candidate == row));
        let next = match (current, forward) {
            (None, _) => 0,
            (Some(at), true) => (at + 1).min(files.len() - 1),
            (Some(at), false) => at.saturating_sub(1),
        };
        let (shown, row) = files[next];
        self.files.pick(row, Pick::Replace);
        self.list.scroll_to_reveal_item(shown);
        self.copied = None;
        cx.notify();
    }

    pub(super) fn open_clean(&mut self, scope: CleanScope, cx: &mut Context<Self>) {
        self.clean_dialog = Some(scope);
        self.settings_open = false;
        cx.notify();
    }

    pub(super) fn close_overlays(&mut self, cx: &mut Context<Self>) {
        self.clean_dialog = None;
        self.settings_open = false;
        self.row_menu = None;
        self.documents.clear();
        cx.notify();
    }

    fn confirm_clean(&mut self, cx: &mut Context<Self>) {
        let paths = match self.clean_dialog.take() {
            Some(CleanScope::Selected) => self.files.selected_paths(),
            Some(CleanScope::All) => self.files.all_paths(),
            None => return,
        };
        self.clean(paths, cx);
        cx.notify();
    }

    pub(super) fn remove_selected(&mut self, cx: &mut Context<Self>) {
        self.files.remove_selected();
        cx.notify();
    }

    pub(super) fn clear_all(&mut self, cx: &mut Context<Self>) {
        self.files.clear();
        self.roots.clear();
        self.collapsed.clear();
        self.filter = Filter::All;
        self.notice = None;
        cx.notify();
    }

    /// The window's only top bar: the mark and name once, settings, and on Windows the
    /// caption buttons. File actions live on the files card.
    fn render_titlebar(&self, theme: &Theme, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        // macOS draws its traffic lights over the bar's left end.
        let lead = if cfg!(target_os = "macos") { px(78.) } else { SP_3 };
        div()
            .id("titlebar")
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(SP_2)
            .h(TITLEBAR_HEIGHT)
            .pl(lead)
            .bg(theme.background)
            // The drag area is a sibling of the buttons, never their parent: GPUI answers
            // Windows' hit test with the first control area in paint order, so a drag area
            // around the caption buttons would turn every click on them into a title-bar click.
            .child(
                div()
                    .id("titlebar-drag")
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(SP_2)
                    .h_full()
                    .window_control_area(WindowControlArea::Drag)
                    .child(mark(theme))
                    .child(heading("metadata"))
                    .child(div().flex_1())
                    .when_some(self.notice.clone(), |bar, notice| bar.child(meta_text(notice, theme).truncate().max_w(px(360.)))),
            )
            .child(icon_button(
                "settings",
                "icons/settings.svg",
                "Settings",
                self.settings_open,
                theme,
                cx.listener(|this, _, _, cx| {
                    this.settings_open = !this.settings_open;
                    cx.notify();
                }),
            ))
            .child(caption_buttons(theme, window))
    }

    fn render_empty(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let primary = theme.primary;
        let swatch = theme.swatch;
        let looks_for = [
            ("Location", swatch.sky),
            ("Device", swatch.lavender),
            ("Author", swatch.peach),
            ("Time", swatch.amber),
            ("Software", swatch.amber),
            ("AI labels", swatch.violet),
        ];
        let promises = [("Stays on this device", swatch.mint), ("Cleaned copy re-read", swatch.sky), ("Signed report", swatch.violet)];

        let title = div()
            .flex()
            .flex_col()
            .items_center()
            .gap(SP_3)
            .child(div().text_size(TEXT_DISPLAY).font_weight(FontWeight::MEDIUM).line_height(px(34.)).child("Drop files or folders"))
            .child(
                div()
                    .max_w(px(400.))
                    .text_center()
                    .text_size(TEXT_BODY)
                    .line_height(px(20.))
                    .text_color(theme.text_secondary)
                    .child("See every hidden field they carry, then clean it away. Nothing is uploaded."),
            );
        let actions = div()
            .flex()
            .flex_col()
            .items_center()
            .gap(SP_3)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(SP_2)
                    .child(button(
                        "add-empty",
                        "Add files",
                        ButtonKind::Primary,
                        true,
                        theme,
                        cx.listener(|this, _, _, cx| this.prompt_for_files(cx)),
                    ))
                    .child(button(
                        "add-folder-empty",
                        "Add folder",
                        ButtonKind::Outline,
                        true,
                        theme,
                        cx.listener(|this, _, _, cx| this.prompt_for_directories(cx)),
                    )),
            )
            .child(
                meta_text(
                    if cfg!(target_os = "macos") {
                        "or press ⌘O. Drop a report or scan .json to check it."
                    } else {
                        "or press Ctrl+O. Drop a report or scan .json to check it."
                    },
                    theme,
                )
                .text_color(theme.text_faint),
            );
        let finds =
            div().flex().flex_col().items_center().gap(SP_3).child(meta_text("It looks for", theme).text_color(theme.text_faint)).child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_center()
                    .gap(SP_2)
                    .max_w(px(460.))
                    .children(looks_for.map(|(name, tone)| badge(name, tone, theme))),
            );
        let kept = div().flex().flex_wrap().justify_center().gap(SP_2).children(promises.map(|(text, tone)| badge(text, tone, theme)));

        let content = div()
            .absolute()
            .top(px(0.))
            .left(px(0.))
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(SP_5)
            .px(SP_5)
            .child(motion::enter(title, "hero-title", 0, 8.))
            .child(motion::enter(actions, "hero-actions", 1, 8.))
            .child(motion::enter(finds, "hero-finds", 2, 8.))
            .child(motion::enter(kept, "hero-kept", 3, 8.));

        div().flex_1().min_h(px(0.)).px(SP_3).pb(SP_3).child(
            div()
                .id("drop-zone")
                .relative()
                .size_full()
                .overflow_hidden()
                .rounded(RADIUS_CARD)
                .border_1()
                .border_color(theme.border)
                .bg(theme.surface)
                .drag_over::<ExternalPaths>(move |style, _, _, _| style.border_color(primary))
                // The screen sits almost out of sight until a drag is over the zone.
                .child(
                    Dither::new(Field::swell(0.6), theme.accent)
                        .cell(4.)
                        .round(RADIUS_CARD_INNER)
                        .element("empty-dither")
                        .opacity(0.14)
                        .drag_over::<ExternalPaths>(|style, _, _, _| style.opacity(0.7)),
                )
                .child(content),
        )
    }

    /// Where the cleaned copies go, asked at the moment of cleaning.
    fn render_clean_dialog(&self, scope: CleanScope, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let paths = match scope {
            CleanScope::Selected => self.files.selected_paths(),
            CleanScope::All => self.files.all_paths(),
        };
        let count = self.files.cleanable_count(&paths);
        let folder_detail = match &self.output {
            OutputChoice::Folder(dir) => dir.display().to_string(),
            _ => "Pick the folder the copies are written to".into(),
        };
        let panel = card(theme)
            .id("clean-dialog")
            .w(px(460.))
            .bg(theme.raised)
            .border_color(theme.border_strong)
            .shadow_lg()
            .occlude()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(SP_1)
                    .p(SP_5)
                    .pb(SP_4)
                    .child(
                        div()
                            .text_size(TEXT_TITLE)
                            .font_weight(FontWeight::MEDIUM)
                            .child(format!("Clean {count} {}", plural(count, "file", "files"))),
                    )
                    .child(meta_text("Choose where the cleaned copies go. Each one is read again before it is saved.", theme)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(SP_2)
                    .px(SP_5)
                    .pb(SP_5)
                    .child(
                        choice(
                            "out-beside",
                            "Copy beside the original",
                            "Saves name.clean.ext next to each file",
                            self.output == OutputChoice::Beside,
                            theme,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.output = OutputChoice::Beside;
                            this.save_settings();
                            cx.notify();
                        })),
                    )
                    .child(
                        choice(
                            "out-replace",
                            "Replace the original",
                            if self.keep_backup {
                                "Overwrites each file after saving a backup beside it"
                            } else {
                                "Overwrites each file; the original cannot be recovered"
                            },
                            self.output == OutputChoice::Replace,
                            theme,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.output = OutputChoice::Replace;
                            this.save_settings();
                            cx.notify();
                        })),
                    )
                    .child(
                        choice("out-folder", "Save to a folder", folder_detail, matches!(self.output, OutputChoice::Folder(_)), theme)
                            .on_click(cx.listener(|this, _, _, cx| this.prompt_for_folder(cx))),
                    )
                    .when(self.output == OutputChoice::Replace, |options| {
                        options.child(switch(
                            "keep-backup",
                            "Keep the original as name.original.ext",
                            self.keep_backup,
                            true,
                            theme,
                            cx.listener(|this, _, _, cx| {
                                this.keep_backup = !this.keep_backup;
                                this.save_settings();
                                cx.notify();
                            }),
                        ))
                    }),
            )
            .child(
                card_footer(theme)
                    .px(SP_5)
                    .child(div().flex_1())
                    .child(button(
                        "clean-cancel",
                        "Cancel",
                        ButtonKind::Outline,
                        true,
                        theme,
                        cx.listener(|this, _, _, cx| this.close_overlays(cx)),
                    ))
                    .child(button(
                        "clean-confirm",
                        format!("Clean {count} {}", plural(count, "file", "files")),
                        ButtonKind::Primary,
                        count > 0,
                        theme,
                        cx.listener(|this, _, _, cx| this.confirm_clean(cx)),
                    )),
            );
        let scrim = div()
            .id("clean-scrim")
            .absolute()
            .top(px(0.))
            .left(px(0.))
            .size_full()
            .bg(theme.scrim)
            .on_click(cx.listener(|this, _, _, cx| this.close_overlays(cx)));
        div()
            .absolute()
            .top(px(0.))
            .left(px(0.))
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(motion::scrim(scrim, "clean-scrim-in"))
            .child(motion::dialog(panel, "clean-dialog-in"))
    }

    fn render_settings(&self, theme: &Theme, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let setting = &self.context_menu;
        let hint = if cfg!(target_os = "macos") {
            "Adds “Inspect with metadata” to Quick Actions and the Services menu in Finder."
        } else {
            "Adds “Inspect with metadata” to the right-click menu. On Windows 11 it is under Show more options."
        };
        let rule = || div().h(px(1.)).my(SP_1).bg(theme.border);
        div()
            .id("settings")
            .absolute()
            // Hangs under the settings icon, which sits left of the caption buttons.
            .right(if cfg!(windows) { px(146.) } else { SP_3 })
            .w(px(340.))
            .flex()
            .flex_col()
            .gap(SP_2)
            .p(SP_4)
            .rounded(RADIUS_CARD)
            .border_1()
            .border_color(theme.border_strong)
            .bg(theme.raised)
            .shadow_lg()
            .occlude()
            .child(heading("What the clean keeps"))
            .child(switch(
                "keep-orientation",
                "Keep orientation",
                self.keep_orientation,
                true,
                theme,
                cx.listener(|this, _, _, cx| {
                    this.keep_orientation = !this.keep_orientation;
                    this.save_settings();
                    cx.notify();
                }),
            ))
            .child(switch(
                "keep-color",
                "Keep color profile",
                self.keep_color_profile,
                true,
                theme,
                cx.listener(|this, _, _, cx| {
                    this.keep_color_profile = !this.keep_color_profile;
                    this.save_settings();
                    cx.notify();
                }),
            ))
            .child(rule())
            .child(heading("Explorer and Finder"))
            .child(switch(
                "context-menu",
                integration::setting_label(),
                setting.enabled,
                !setting.busy,
                theme,
                cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_context_menu(cx)),
            ))
            .child(meta_text(hint, theme))
            .when_some(setting.error.clone(), |panel, error| panel.child(meta_text(error, theme).text_color(theme.swatch.rose.ink)))
            .when_some(self.engine.public_key(), |panel, key| {
                panel
                    .child(rule())
                    .child(heading("Report signing key"))
                    .child(meta_text(format!("Reports are signed on this device with key {}", short_key(&key)), theme))
            })
    }
}

/// Minimize, maximize and close, drawn in Windows' own glyph font. Windows handles the
/// clicks are plain handlers here: routing them through Windows' non-client hit test
/// left them dead.
#[cfg(windows)]
fn caption_buttons(theme: &Theme, window: &Window) -> impl IntoElement {
    let caption = |id: &'static str, glyph: &'static str, hover_fill: gpui::Hsla, hover_text: gpui::Hsla, act: fn(&mut Window)| {
        div()
            .id(id)
            .flex()
            .items_center()
            .justify_center()
            .w(px(46.))
            .h_full()
            .font_family(FONT_CAPTION)
            .text_size(px(10.))
            .text_color(theme.text_secondary)
            .hover(move |style| style.bg(hover_fill).text_color(hover_text))
            .child(glyph)
            .on_click(move |_, window, _| act(window))
    };
    let restore = if window.is_maximized() { "\u{E923}" } else { "\u{E922}" };
    div()
        .flex()
        .h_full()
        .ml(SP_2)
        .child(caption("caption-min", "\u{E921}", theme.hover, theme.foreground, |w| w.minimize_window()))
        .child(caption("caption-max", restore, theme.hover, theme.foreground, |w| w.zoom_window()))
        .child(caption("caption-close", "\u{E8BB}", theme.caption_close, theme.on_primary, |w| w.remove_window()))
}

#[cfg(not(windows))]
fn caption_buttons(_theme: &Theme, _window: &Window) -> impl IntoElement {
    div().w(SP_2)
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::new();
        let drop_fill = theme.selection;
        let root = div()
            .id("workspace")
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &AddFiles, _, cx| this.prompt_for_files(cx)))
            .on_action(cx.listener(|this, _: &SelectAll, _, cx| {
                this.files.select_all();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &RemoveSelected, _, cx| this.remove_selected(cx)))
            .on_action(cx.listener(|this, _: &SelectNext, _, cx| this.step(true, cx)))
            .on_action(cx.listener(|this, _: &SelectPrevious, _, cx| this.step(false, cx)))
            .on_action(cx.listener(|this, _: &CloseSettings, _, cx| this.close_overlays(cx)))
            .on_action(cx.listener(|this, _: &OpenSelected, _, cx| this.open_active(cx)))
            .on_action(cx.listener(|this, _: &RevealSelected, _, cx| this.reveal_active(cx)))
            .on_action(cx.listener(|this, _: &CopyPath, _, cx| this.copy_active_path(cx)))
            .on_action(cx.listener(|this, _: &CleanSelected, _, cx| this.clean_selected_from_keyboard(cx)))
            .on_action(cx.listener(|this, _: &SaveReport, _, cx| this.save_report(cx)))
            .on_action(cx.listener(|this, _: &ExportScan, _, cx| this.export_active_scan(cx)))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| this.add_paths(paths.paths().to_vec(), cx)))
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.background)
            .text_color(theme.foreground)
            .font_family(FONT)
            .text_size(TEXT_BODY)
            .child(self.render_titlebar(&theme, window, cx));

        let root = if self.files.is_empty() {
            root.child(self.render_empty(&theme, cx))
        } else {
            root.child(
                div()
                    .id("body")
                    .flex()
                    .flex_1()
                    .min_h(px(0.))
                    .pl(SP_3)
                    .pb(SP_3)
                    .overflow_hidden()
                    .drag_over::<ExternalPaths>(move |style, _, _, _| style.bg(drop_fill))
                    .child(self.render_list(&theme, window, cx))
                    .child(self.render_detail(&theme, cx)),
            )
        };
        let root = root.when_some(self.clean_dialog, |root, scope| root.child(self.render_clean_dialog(scope, &theme, cx)));
        let root = root.when(!self.documents.is_empty(), |root| root.child(self.render_documents(&theme, cx)));
        let root = root.when(self.settings_open, |root| {
            root.child(motion::popover(self.render_settings(&theme, cx), "settings-open", TITLEBAR_HEIGHT + SP_1))
        });
        match self.row_menu.clone() {
            Some(menu) => root.child(self.render_row_menu(&menu, window, &theme, cx)),
            None => root,
        }
    }
}

pub fn plural<'a>(count: usize, one: &'a str, many: &'a str) -> &'a str {
    if count == 1 { one } else { many }
}

fn short_key(key: &str) -> String {
    key.chars().take(12).collect::<String>() + "…"
}

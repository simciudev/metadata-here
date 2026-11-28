use std::cell::Cell;
use std::ops::Range;
use std::path::Path;
use std::rc::Rc;
use std::time::Instant;

use gpui::{
    Animation, AnimationExt, AnyElement, BorderStyle, Bounds, ClickEvent, Context, Corners, Edges, FontWeight, ListOffset, ListState,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, SharedString, Transformation, Window, canvas, div, list, point,
    prelude::*, px, quad, radians,
};
use metadata_here::Category;

use super::controls::{ButtonKind, badge, button, button_sm, card, card_footer, file_icon, icon, icon_button, meta_text, tab, tabs_track};
use super::menu::MenuTarget;
use super::motion;
use super::theme::*;
use super::workspace::{CleanScope, Workspace, plural};
use crate::state::{Filter, Row, RowState, human_size};
use crate::tree::Item;

const RIGHT_WIDTH: f32 = 320.;
const INDENT: f32 = 18.;

impl Workspace {
    /// The files card: actions on top, the tree in the middle, the clean actions below.
    pub(super) fn render_list(&self, theme: &Theme, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let has_selection = self.files.selection_len() > 0;
        let selected = self.files.selected_paths();
        let can_clean_selected = self.files.cleanable_count(&selected) > 0;
        let can_clean_all = self.files.cleanable_count(&self.files.all_paths()) > 0;
        let busy = self.files.busy_count();
        let count = self.sync_list(window);

        let list = list(self.list.clone(), cx.processor(|this, ix: usize, _window, cx| this.render_item(ix, cx))).size_full();

        // The counts live in the filters: how many files, and how many of each kind.
        let indicator = self.tab_indicator(theme);
        let lifted_tab = indicator.is_none();
        let store = self.tab_bounds.clone();
        let tabs = tabs_track(theme)
            .relative()
            .children(indicator)
            .children(Filter::ALL.map(|filter| {
                let matching = self.files.rows().iter().filter(|row| filter.matches(row)).count();
                let active = self.filter == filter;
                tab(("filter", filter as usize), filter.label(), matching, active, active && lifted_tab, theme)
                    .on_click(cx.listener(move |this, _, _, cx| this.set_filter(filter, cx)))
            }))
            // Remember where the tabs landed, so the next frame can place and slide the
            // background under the active one.
            .on_children_prepainted(move |children, window, _cx| {
                let tabs = children[children.len().saturating_sub(Filter::ALL.len())..].to_vec();
                if *store.borrow() != tabs {
                    *store.borrow_mut() = tabs;
                    window.refresh();
                }
            });
        let folders_open = self.collapsed.is_empty();
        let header = div()
            .flex()
            .flex_shrink_0()
            .flex_wrap()
            .items_center()
            .gap(SP_2)
            .px(SP_3)
            .py(SP_3)
            .border_b_1()
            .border_color(theme.border)
            .child(tabs)
            .when(busy > 0, |head| {
                head.child(motion::breathe(meta_text(format!("{busy} working"), theme).text_color(theme.text_faint).ml(SP_1), "busy-count"))
            })
            .child(div().flex_1())
            .when(!self.roots.is_empty(), |head| {
                head.child(icon_button(
                    "fold-all",
                    if folders_open { "icons/unfold-less.svg" } else { "icons/unfold-more.svg" },
                    if folders_open { "Collapse all folders" } else { "Expand all folders" },
                    false,
                    theme,
                    cx.listener(|this, _, _, cx| this.toggle_all_folders(cx)),
                ))
            })
            .when(has_selection, |head| {
                head.child(icon_button(
                    "remove",
                    "icons/trash.svg",
                    "Remove selected from the list",
                    false,
                    theme,
                    cx.listener(|this, _, _, cx| this.remove_selected(cx)),
                ))
            })
            .child(button_sm("add", "Add files", ButtonKind::Outline, true, theme, cx.listener(|this, _, _, cx| this.prompt_for_files(cx))))
            .child(button_sm(
                "add-folder",
                "Add folder",
                ButtonKind::Outline,
                true,
                theme,
                cx.listener(|this, _, _, cx| this.prompt_for_directories(cx)),
            ));

        let body = if count == 0 {
            div()
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .child(meta_text(format!("No {} files", self.filter.label().to_lowercase()), theme).text_color(theme.text_faint))
                .into_any_element()
        } else {
            div()
                .relative()
                .flex_1()
                .min_h(px(0.))
                .py(SP_2)
                .pl(SP_2)
                .pr(px(14.))
                .child(list)
                .child(scrollbar(self.list.clone(), self.scroll_grab.clone(), theme))
                .into_any_element()
        };

        card(theme).flex_1().min_w(px(0.)).child(header).child(body).child(
            card_footer(theme)
                .child(meta_text(selection_summary(self.files.selection_len()), theme).text_color(theme.text_faint))
                .child(button_sm("clear", "Clear all", ButtonKind::Ghost, true, theme, cx.listener(|this, _, _, cx| this.clear_all(cx))))
                .child(div().flex_1())
                .child(button(
                    "clean-selected",
                    "Clean selected",
                    ButtonKind::Outline,
                    can_clean_selected,
                    theme,
                    cx.listener(|this, _, _, cx| this.open_clean(CleanScope::Selected, cx)),
                ))
                .child(button(
                    "clean-all",
                    "Clean all",
                    ButtonKind::Primary,
                    can_clean_all,
                    theme,
                    cx.listener(|this, _, _, cx| this.open_clean(CleanScope::All, cx)),
                )),
        )
    }
}

impl Workspace {
    /// Lays out this frame's tree, works out how far each folder animation has got, and
    /// keeps the list's item count and measured heights in step with both.
    fn sync_list(&self, window: &mut Window) -> usize {
        let items = self.items();
        let (reveal, moving) = self.reveal(&items);
        let count = items.len();
        if self.list.item_count() != count {
            // A changed tree: keep the first visible row where it was.
            let top = self.list.logical_scroll_top();
            self.list.reset(count);
            self.list.scroll_to(ListOffset { item_ix: top.item_ix.min(count.saturating_sub(1)), offset_in_item: top.offset_in_item });
        }
        if let Some(range) = moving {
            // These rows change height every frame: have the list measure them again.
            self.list.splice(range.clone(), range.len());
            window.request_animation_frame();
        }
        *self.shown.borrow_mut() = items;
        *self.reveal.borrow_mut() = reveal;
        count
    }

    /// How much of each row is showing, 0..1, and the rows that are moving. Under a folder
    /// that is opening or closing, a band as tall as all its rows grows or shrinks, and
    /// each row shows the part of itself that falls inside the band: top to bottom, like an
    /// accordion.
    fn reveal(&self, items: &[Item]) -> (Vec<f32>, Option<Range<usize>>) {
        let mut reveal = vec![1.; items.len()];
        let mut moving: Option<Range<usize>> = None;
        if motion::reduced() {
            return (reveal, moving);
        }
        for (folder_ix, item) in items.iter().enumerate() {
            let Item::Folder { path, depth, .. } = item else { continue };
            let band = if self.closing.contains(path) {
                let Some(at) = self.toggled.get(path) else { continue };
                1. - motion::progress(*at, motion::FOLD_CLOSE)
            } else {
                match self.opened.get(path) {
                    Some(at) if motion::running(*at, motion::FOLD_OPEN) => motion::progress(*at, motion::FOLD_OPEN),
                    _ => continue,
                }
            };
            let first = folder_ix + 1;
            let inside = items[first..].iter().take_while(|row| row.depth() > *depth).count();
            if inside == 0 {
                continue;
            }
            let shown_rows = band * inside as f32;
            for k in 0..inside {
                reveal[first + k] = reveal[first + k].min((shown_rows - k as f32).clamp(0., 1.));
            }
            grow(&mut reveal, first..first + inside, band, &mut moving);
        }

        // Rows that just arrived: each run of new rows grows in as one band.
        let arrived = |item: &Item| -> Option<Instant> {
            let at = match item {
                Item::File { row, .. } => self.files.rows().get(*row).and_then(|row| self.arrived.get(&row.path).copied()),
                Item::Folder { path, .. } => self.root_arrived.iter().filter(|(root, _)| path.starts_with(root)).map(|(_, at)| *at).min(),
            };
            at.filter(|at| motion::running(*at, motion::ARRIVE))
        };
        let mut ix = 0;
        while ix < items.len() {
            let Some(mut at) = arrived(&items[ix]) else {
                ix += 1;
                continue;
            };
            let start = ix;
            while ix < items.len() {
                match arrived(&items[ix]) {
                    Some(this) => at = at.min(this),
                    None => break,
                }
                ix += 1;
            }
            grow(&mut reveal, start..ix, motion::progress(at, motion::ARRIVE), &mut moving);
        }
        (reveal, moving)
    }

    /// One row of the tree, clipped to the part of it an opening or closing folder reveals.
    fn render_item(&self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let theme = Theme::new();
        let Some(item) = self.shown.borrow().get(ix).cloned() else { return div().into_any_element() };
        let revealed = self.reveal.borrow().get(ix).copied().unwrap_or(1.);
        let (row, path) = match item {
            Item::Folder { path, name, depth, files, .. } => {
                // The chevron shows where the folder is going, even while it animates.
                let open = !self.collapsed.contains(&path);
                let turned = self.toggled.get(&path).copied();
                let toggle = path.clone();
                let menu_path = path.clone();
                let row = render_folder(&name, depth, files, open, turned, &path, ix, &theme)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle_folder(toggle.clone(), cx)))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                            this.open_row_menu(MenuTarget::Folder(menu_path.clone()), event.position, cx)
                        }),
                    );
                (row, path)
            }
            Item::File { row, depth } => {
                let Some(file) = self.files.rows().get(row) else { return div().into_any_element() };
                let selected = self.files.is_selected(&file.path);
                let menu_path = file.path.clone();
                let element = render_file(file, depth, ix, selected, &theme)
                    .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| this.click_row(row, event.modifiers(), cx)))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                            this.open_row_menu(MenuTarget::File(menu_path.clone()), event.position, cx)
                        }),
                    );
                (element, file.path.clone())
            }
        };
        if revealed < 1. {
            // The band's edge: the row is cut off at the height revealed so far and fades
            // with it, so a row never pops in whole.
            return div().h(ROW_HEIGHT * revealed).overflow_hidden().opacity(revealed).child(row).into_any_element();
        }
        if let Some(at) = self.filter_changed.filter(|at| motion::running(*at, motion::FILTER_FADE)) {
            return motion::fade_in(row, SharedString::from(format!("filter-{}-{at:?}", path.display())), motion::FILTER_FADE);
        }
        row.into_any_element()
    }

    /// The raised background under the active filter tab. It sits where the tab was laid
    /// out last frame and slides there from the previous tab after a switch. `None` until
    /// the tabs have been laid out once; the active tab then draws its own background.
    fn tab_indicator(&self, theme: &Theme) -> Option<AnyElement> {
        let bounds = self.tab_bounds.borrow();
        let first = bounds.first()?.origin.x;
        let place = |filter: Filter| bounds.get(filter as usize).map(|b| (f32::from(b.origin.x - first), f32::from(b.size.width)));
        let (x, width) = place(self.filter)?;
        let pad = f32::from(SP_0);
        let base = div()
            .absolute()
            .top(SP_0)
            .h(px(26.))
            .rounded(RADIUS_SMALL)
            .border_1()
            .border_color(theme.border_strong)
            .bg(theme.raised)
            .child(div().absolute().top(px(0.)).left(px(0.)).size_full().rounded(px(7.)).border_t_1().border_color(theme.highlight_soft));
        let sliding = self.filter_changed.filter(|at| motion::running(*at, motion::TAB_SLIDE)).zip(place(self.filter_from));
        Some(match sliding {
            Some((_, (from_x, from_width))) => base
                .with_animation(
                    ("tab-indicator", self.filter_generation),
                    Animation::new(motion::TAB_SLIDE).with_easing(motion::ease_in_out),
                    move |el, p| el.left(px(pad + from_x + (x - from_x) * p)).w(px(from_width + (width - from_width) * p)),
                )
                .into_any_element(),
            None => base.left(px(pad + x)).w(px(width)).into_any_element(),
        })
    }
}

/// Reveals `rows` as a band that is `band` (0..1) of their total height: each row shows
/// the part of itself inside the band, top to bottom.
fn grow(reveal: &mut [f32], rows: Range<usize>, band: f32, moving: &mut Option<Range<usize>>) {
    let shown = band * rows.len() as f32;
    for (k, ix) in rows.clone().enumerate() {
        reveal[ix] = reveal[ix].min((shown - k as f32).clamp(0., 1.));
    }
    *moving = Some(match moving.take() {
        Some(seen) => seen.start.min(rows.start)..seen.end.max(rows.end),
        None => rows,
    });
}

fn selection_summary(selected: usize) -> String {
    match selected {
        0 => "Nothing selected".into(),
        n => format!("{n} selected"),
    }
}

/// The shared shell of a tree row: indented by depth, rounded to the card's inner radius.
fn tree_row(ix: usize, depth: usize, theme: &Theme) -> gpui::Stateful<gpui::Div> {
    div()
        .id(("item", ix))
        .flex()
        .items_center()
        .w_full()
        .h(ROW_HEIGHT)
        .gap(SP_3)
        .pl(px(12. + INDENT * depth as f32))
        .pr(SP_3)
        .rounded(RADIUS_SMALL)
        .overflow_hidden()
        .text_color(theme.foreground)
}

#[allow(clippy::too_many_arguments)]
fn render_folder(
    name: &str,
    depth: usize,
    files: usize,
    open: bool,
    turned: Option<Instant>,
    path: &Path,
    ix: usize,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let hover = theme.hover;
    tree_row(ix, depth, theme)
        .gap(SP_2)
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .child(chevron(open, turned, path, theme))
        .child(icon(if open { "icons/folder-open.svg" } else { "icons/folder.svg" }, 18., theme.accent))
        .child(div().flex_1().min_w(px(0.)).truncate().font_weight(FontWeight::MEDIUM).child(name.to_string()))
        .child(meta_text(format!("{files} {}", plural(files, "file", "files")), theme).text_color(theme.text_faint))
}

/// A chevron that points right when closed and down when open, and turns between them.
fn chevron(open: bool, turned: Option<Instant>, path: &Path, theme: &Theme) -> gpui::AnyElement {
    const QUARTER: f32 = std::f32::consts::FRAC_PI_2;
    let to = if open { QUARTER } else { 0. };
    let glyph = icon("icons/chevron-right.svg", 14., theme.text_faint);
    match turned.filter(|at| motion::running(*at, motion::FOLD_OPEN)) {
        Some(at) => {
            let from = QUARTER - to;
            let id = SharedString::from(format!("chevron-{}-{:?}", path.display(), at));
            glyph
                .with_animation(id, Animation::new(motion::FOLD_OPEN).with_easing(motion::ease_out), move |glyph, p| {
                    glyph.with_transformation(Transformation::rotate(radians(from + (to - from) * p)))
                })
                .into_any_element()
        }
        None => glyph.with_transformation(Transformation::rotate(radians(to))).into_any_element(),
    }
}

fn render_file(row: &Row, depth: usize, ix: usize, selected: bool, theme: &Theme) -> gpui::Stateful<gpui::Div> {
    let facts = match (&row.inspection, row.field_count()) {
        (Some(inspection), Some(fields)) => {
            format!("{} · {} · {fields} {}", inspection.format.name(), human_size(inspection.size), plural(fields, "field", "fields"))
        }
        _ => String::new(),
    };
    let (status, tone) = row.status();
    let hover = theme.hover;
    // Under a folder, the chevron column stays empty so the icon lines up with the folder's.
    let lead = if depth > 0 { px(14.) } else { px(0.) };
    tree_row(ix, depth, theme)
        .cursor_default()
        .when(selected, |r| r.bg(theme.selection))
        .when(!selected, |r| r.hover(move |s| s.bg(hover)))
        .when(depth > 0, |r| r.gap(SP_2).child(div().flex_shrink_0().w(lead)))
        .child(icon(file_icon(&row.path), 18., if selected { theme.accent } else { theme.text_secondary }))
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .ml(if depth > 0 { SP_1 } else { px(0.) })
                .flex()
                .flex_col()
                .gap(SP_0)
                .child(div().truncate().font_weight(FontWeight::MEDIUM).child(row.name.clone()))
                .when(!facts.is_empty(), |col| col.child(meta_text(facts, theme).text_color(theme.text_faint).truncate())),
        )
        // Findings, then the status, packed to the right edge. "Ready" is the normal
        // state of every row, so it is left unsaid; only work and outcomes get a pill.
        .child(
            div()
                .max_w(px(RIGHT_WIDTH))
                .flex()
                .justify_end()
                .gap(SP_1)
                .overflow_hidden()
                .when_some(failure(row), |cell, reason| cell.child(meta_text(reason, theme).text_color(theme.swatch.rose.ink).truncate()))
                .children(
                    row.findings().into_iter().take(3).map(|category| badge(chip_label(category), theme.category_swatch(category), theme)),
                )
                .when(!matches!(row.state, RowState::Ready), |cell| {
                    let pill = badge(status, theme.status_swatch(tone), theme);
                    cell.child(if row.is_busy() { motion::breathe(pill, ("busy", ix)) } else { pill.into_any_element() })
                }),
        )
}

/// An always-visible scrollbar for the list: a thin thumb you can drag, or click the
/// track to jump. It reads the list's scroll position at paint time, so it never lags.
fn scrollbar(state: ListState, grab: Rc<Cell<Option<Pixels>>>, theme: &Theme) -> impl IntoElement {
    let (idle, held) = (theme.border_strong, theme.text_faint);
    div().absolute().top(SP_2).bottom(SP_2).right(px(3.)).w(px(8.)).child(
        canvas(
            {
                let state = state.clone();
                move |bounds, _window, _cx| {
                    let offset = state.scroll_px_offset_for_scrollbar().y;
                    let max = state.max_offset_for_scrollbar().height;
                    let viewport = state.viewport_bounds().size.height;
                    if max <= px(0.) || viewport <= px(0.) {
                        return None;
                    }
                    let track = bounds.size.height;
                    let thumb = (track * (viewport / (viewport + max))).max(px(28.));
                    let top = (track - thumb) * (-offset / max).clamp(0., 1.);
                    Some((Bounds { origin: point(bounds.origin.x + px(1.), bounds.origin.y + top), size: gpui::size(px(6.), thumb) }, max))
                }
            },
            move |bounds, thumb, window, _cx| {
                let Some((thumb, max)) = thumb else { return };
                let color = if grab.get().is_some() { held } else { idle };
                window.paint_quad(quad(
                    thumb,
                    Corners::all(px(3.)),
                    color,
                    Edges::default(),
                    gpui::transparent_black(),
                    BorderStyle::default(),
                ));
                let travel = bounds.size.height - thumb.size.height;
                let set = {
                    let state = state.clone();
                    move |thumb_top: Pixels| {
                        let ratio = (thumb_top / travel).clamp(0., 1.);
                        state.set_offset_from_scrollbar(point(px(0.), max * ratio));
                    }
                };
                window.on_mouse_event({
                    let grab = grab.clone();
                    let set = set.clone();
                    let state = state.clone();
                    move |event: &MouseDownEvent, phase, window, cx| {
                        if !phase.bubble() || event.button != MouseButton::Left || !bounds.contains(&event.position) {
                            return;
                        }
                        state.scrollbar_drag_started();
                        let offset = if thumb.contains(&event.position) {
                            event.position.y - thumb.origin.y
                        } else {
                            set(event.position.y - bounds.origin.y - thumb.size.height / 2.);
                            thumb.size.height / 2.
                        };
                        grab.set(Some(offset));
                        cx.stop_propagation();
                        window.refresh();
                    }
                });
                window.on_mouse_event({
                    let grab = grab.clone();
                    let state = state.clone();
                    move |event: &MouseMoveEvent, _, window, _cx| {
                        let Some(offset) = grab.get() else { return };
                        if event.pressed_button != Some(MouseButton::Left) {
                            grab.set(None);
                            state.scrollbar_drag_ended();
                            window.refresh();
                            return;
                        }
                        set(event.position.y - bounds.origin.y - offset);
                        window.refresh();
                    }
                });
                window.on_mouse_event(move |_: &MouseUpEvent, _, window, _cx| {
                    if grab.take().is_some() {
                        state.scrollbar_drag_ended();
                        window.refresh();
                    }
                });
            },
        )
        .size_full(),
    )
}

fn failure(row: &Row) -> Option<String> {
    match &row.state {
        RowState::Failed(reason) => Some(reason.clone()),
        _ => None,
    }
}

pub fn chip_label(category: Category) -> &'static str {
    match category {
        Category::Ai => "AI",
        other => other.label(),
    }
}

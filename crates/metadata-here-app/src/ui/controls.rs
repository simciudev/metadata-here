//! Small reusable controls drawn from theme tokens.

use gpui::{
    App, BoxShadow, ClickEvent, Div, ElementId, FontWeight, Hsla, Pixels, SharedString, Stateful, Window, div, point, prelude::*, px,
};

use super::dither::{Dither, Field};
use super::theme::*;

/// Button variants, after coss ui: a 1 px border, a 1 px highlight along the top inner
/// edge, and a small shadow only under the filled one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    /// Brand blue. One per area at most.
    Primary,
    /// A bordered, barely filled control for everything else you press.
    Outline,
    /// No border or fill until hovered, for the title bar.
    Ghost,
}

pub fn button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    kind: ButtonKind,
    enabled: bool,
    theme: &Theme,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    sized_button(id, label, kind, CONTROL_HEIGHT, enabled, theme, on_click)
}

/// The same button at the title bar's height.
pub fn button_sm(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    kind: ButtonKind,
    enabled: bool,
    theme: &Theme,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    sized_button(id, label, kind, CONTROL_HEIGHT_SM, enabled, theme, on_click).px(px(10.))
}

fn sized_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    kind: ButtonKind,
    height: Pixels,
    enabled: bool,
    theme: &Theme,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let clear = gpui::transparent_black();
    let (fill, text, border, highlight, hover, pressed) = match kind {
        ButtonKind::Primary => {
            (theme.primary, theme.on_primary, theme.primary, theme.highlight, theme.primary.opacity(0.9), theme.primary_pressed)
        }
        ButtonKind::Outline => (theme.input, theme.foreground, theme.border_strong, theme.highlight_soft, theme.input_hover, theme.chip),
        ButtonKind::Ghost => (clear, theme.text_secondary, clear, clear, theme.hover, theme.chip),
    };
    let shadow = match kind {
        ButtonKind::Primary => vec![BoxShadow {
            color: theme.primary.opacity(0.24),
            offset: point(px(0.), px(1.)),
            blur_radius: px(2.),
            spread_radius: px(0.),
        }],
        _ => Vec::new(),
    };
    let text_hover = if kind == ButtonKind::Ghost { theme.foreground } else { text };
    div()
        .id(id)
        .relative()
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .h(height)
        .px(px(11.))
        .rounded(RADIUS_ITEM)
        .border_1()
        .border_color(border)
        .bg(fill)
        .shadow(shadow)
        .text_color(text)
        .text_size(TEXT_BODY)
        .font_weight(FontWeight::MEDIUM)
        .whitespace_nowrap()
        // The light on the top inner edge; it follows the corner radius and fades at the sides.
        .child(div().absolute().top(px(0.)).left(px(0.)).size_full().rounded(px(9.)).border_t_1().border_color(highlight))
        .child(label.into())
        .when(!enabled, |b| b.opacity(0.64))
        .when(enabled, |b| {
            b.cursor_pointer().hover(move |s| s.bg(hover).text_color(text_hover)).active(move |s| s.bg(pressed)).on_click(on_click)
        })
}

/// The app's one pill: a quiet filled capsule, no outline, text in the foreground
/// color. Only the leading dot carries the status color.
fn capsule(theme: &Theme) -> Div {
    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap(SP_2)
        .h(PILL_HEIGHT)
        .px(px(10.))
        .rounded_full()
        .bg(theme.chip)
        .text_size(TEXT_META)
        .text_color(theme.foreground)
        .whitespace_nowrap()
}

fn dot(color: Hsla) -> Div {
    div().flex_shrink_0().size(px(6.)).rounded_full().bg(color)
}

/// A status word: colored dot, then the label.
pub fn badge(label: impl Into<SharedString>, swatch: Swatch, theme: &Theme) -> Div {
    capsule(theme).pl(SP_2).child(dot(swatch.ink)).child(label.into())
}

/// Two facts in one capsule split by a hairline: `Passed | 4 removed`.
pub fn split_pill(lead: impl Into<SharedString>, rest: impl Into<SharedString>, swatch: Swatch, theme: &Theme) -> Div {
    capsule(theme)
        .pl(SP_2)
        .child(dot(swatch.ink))
        .child(div().font_weight(FontWeight::MEDIUM).child(lead.into()))
        .child(div().w(px(1.)).h(px(12.)).bg(theme.divider))
        .child(div().text_color(theme.text_secondary).child(rest.into()))
}

/// A two-state switch with its label; the whole row is clickable.
pub fn switch(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    on: bool,
    enabled: bool,
    theme: &Theme,
    on_toggle: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let track = div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .w(px(30.))
        .h(px(18.))
        .p(SP_0)
        .rounded_full()
        .border_1()
        .border_color(if on { theme.primary } else { theme.border_strong })
        .bg(if on { theme.primary } else { theme.input })
        .when(on, |t| t.justify_end())
        .child(div().size(px(12.)).rounded_full().bg(if on { theme.on_primary } else { theme.text_faint }));
    div()
        .id(id)
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap(SP_3)
        .h(CONTROL_HEIGHT)
        .text_size(TEXT_BODY)
        .text_color(if on { theme.foreground } else { theme.text_secondary })
        .whitespace_nowrap()
        .child(track)
        .child(label.into())
        .when(!enabled, |s| s.opacity(0.64))
        .when(enabled, |s| s.cursor_pointer().on_click(on_toggle))
}

/// The app mark: a dither orb, the same picture as the app icon.
pub fn mark(theme: &Theme) -> Div {
    div()
        .flex_shrink_0()
        .relative()
        .size(px(24.))
        .rounded(px(7.))
        .border_1()
        .border_color(theme.border_strong)
        .bg(theme.raised)
        .overflow_hidden()
        .child(Dither::new(Field::glow((0.5, 0.46), 0.52), theme.accent).cell(2.).round(6.).element("mark-dither"))
}

/// A plain sentence-case heading above a group of facts.
pub fn heading(text: impl Into<SharedString>) -> Div {
    div().text_size(TEXT_BODY).font_weight(FontWeight::MEDIUM).child(text.into())
}

pub fn meta_text(text: impl Into<SharedString>, theme: &Theme) -> Div {
    div().text_size(TEXT_META).text_color(theme.text_secondary).child(text.into())
}

/// A section's header: a heading and one line under it, with an optional pill on the right.
pub fn section_head(title: impl Into<SharedString>, blurb: impl Into<SharedString>, pill: Option<Div>, theme: &Theme) -> Div {
    div()
        .flex()
        .items_start()
        .justify_between()
        .gap(SP_3)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(SP_0)
                .min_w(px(0.))
                .child(heading(title))
                .child(meta_text(blurb, theme).text_color(theme.text_faint)),
        )
        .when_some(pill, |head, pill| head.child(pill))
}

/// A Hugeicons glyph from `assets/icons`, drawn in `color`.
pub fn icon(name: &'static str, size: f32, color: Hsla) -> gpui::Svg {
    gpui::svg().path(name).flex_shrink_0().size(px(size)).text_color(color)
}

/// The icon for a file, by extension.
pub fn file_icon(path: &std::path::Path) -> &'static str {
    let extension = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    match extension.as_str() {
        "pdf" => "icons/pdf.svg",
        "jpg" | "jpeg" | "png" | "webp" | "gif" | "tif" | "tiff" | "heic" | "avif" | "bmp" => "icons/image.svg",
        "doc" | "docx" | "odt" | "rtf" => "icons/doc.svg",
        "xls" | "xlsx" | "ods" | "csv" => "icons/xls.svg",
        "ppt" | "pptx" | "odp" => "icons/ppt.svg",
        "mp4" | "mov" | "mkv" | "webm" | "avi" | "m4v" => "icons/video.svg",
        "mp3" | "flac" | "ogg" | "wav" | "m4a" | "aac" | "opus" => "icons/audio.svg",
        _ => "icons/file.svg",
    }
}

/// A square ghost button holding one icon. GPUI has no accessible label, so the
/// tooltip names it.
pub fn icon_button(
    id: impl Into<ElementId>,
    glyph: &'static str,
    label: &'static str,
    active: bool,
    theme: &Theme,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let (hover, pressed) = (theme.hover, theme.chip);
    div()
        .id(id)
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .size(CONTROL_HEIGHT_SM)
        .rounded(RADIUS_ITEM)
        .cursor_pointer()
        .when(active, |b| b.bg(theme.chip))
        .hover(move |s| s.bg(hover))
        .active(move |s| s.bg(pressed))
        .tooltip(move |window, cx| Tooltip::new(label).build(window, cx))
        .child(icon(glyph, 16., if active { theme.foreground } else { theme.text_secondary }))
        .on_click(on_click)
}

/// A minimal text tooltip.
pub struct Tooltip(SharedString);

impl Tooltip {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self(text.into())
    }

    pub fn build(self, _window: &mut Window, cx: &mut App) -> gpui::AnyView {
        cx.new(|_| self).into()
    }
}

impl gpui::Render for Tooltip {
    fn render(&mut self, _window: &mut Window, _cx: &mut gpui::Context<Self>) -> impl IntoElement {
        let theme = Theme::new();
        div()
            .mt(SP_1)
            .px(SP_2)
            .py(SP_1)
            .rounded(RADIUS_SMALL)
            .border_1()
            .border_color(theme.border_strong)
            .bg(theme.raised)
            .font_family(FONT)
            .text_size(TEXT_META)
            .text_color(theme.foreground)
            .child(self.0.clone())
    }
}

/// A card after coss ui: rounded, bordered, a hair of light on its top edge.
/// Compose it from `card_header`, a body, and `card_footer`.
pub fn card(theme: &Theme) -> Div {
    div()
        .relative()
        .flex()
        .flex_col()
        .min_h(px(0.))
        .overflow_hidden()
        .rounded(RADIUS_CARD)
        .border_1()
        .border_color(theme.border)
        .bg(theme.surface)
        .child(div().absolute().top(px(0.)).left(px(0.)).size_full().rounded(px(15.)).border_t_1().border_color(theme.highlight_soft))
}

/// A card's top row: title and one line under it on the left, actions on the right.
pub fn card_header(title: impl Into<SharedString>, description: impl Into<SharedString>, theme: &Theme) -> Div {
    div().flex().flex_shrink_0().items_center().gap(SP_3).min_h(px(60.)).px(SP_4).py(SP_3).border_b_1().border_color(theme.border).child(
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.))
            .gap(SP_0)
            .child(heading(title).truncate())
            .child(meta_text(description, theme).text_color(theme.text_faint).truncate()),
    )
}

pub fn card_footer(theme: &Theme) -> Div {
    div().flex().flex_shrink_0().items_center().gap(SP_2).min_h(px(56.)).px(SP_4).py(SP_3).border_t_1().border_color(theme.border)
}

/// One choice in a dialog: a radio dot, a title and a line explaining it.
pub fn choice(
    id: impl Into<ElementId>,
    title: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    chosen: bool,
    theme: &Theme,
) -> Stateful<Div> {
    let hover = theme.input_hover;
    let radio = div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .mt(px(1.))
        .size(px(16.))
        .rounded_full()
        .border_1()
        .border_color(if chosen { theme.primary } else { theme.border_strong })
        .bg(if chosen { theme.primary } else { theme.input })
        .when(chosen, |r| r.child(div().size(px(6.)).rounded_full().bg(theme.on_primary)));
    div()
        .id(id)
        .flex()
        .items_start()
        .gap(SP_3)
        .p(SP_3)
        .rounded(RADIUS_ITEM)
        .border_1()
        .cursor_pointer()
        .when(chosen, |c| c.border_color(theme.primary).bg(theme.selection))
        .when(!chosen, |c| c.border_color(theme.border).bg(theme.input).hover(move |s| s.bg(hover)))
        .child(radio)
        .child(div().flex().flex_col().gap(SP_0).min_w(px(0.)).child(heading(title)).child(meta_text(detail, theme).truncate()))
}

/// The track a row of tabs sits in, after coss ui: an inset well with 2 pt inside.
pub fn tabs_track(theme: &Theme) -> Div {
    div().flex().flex_shrink_0().items_center().p(SP_0).rounded(RADIUS_ITEM).border_1().border_color(theme.border).bg(theme.input)
}

/// One tab: a label and its count. `lifted` draws the active tab's own background;
/// normally a sliding indicator under the tabs does that, so only the first frame,
/// before the tabs are measured, needs it.
pub fn tab(id: impl Into<ElementId>, label: &'static str, count: usize, active: bool, lifted: bool, theme: &Theme) -> Stateful<Div> {
    let hover = theme.foreground;
    div()
        .id(id)
        .relative()
        .flex()
        .items_center()
        .gap(px(6.))
        .h(px(26.))
        .px(px(10.))
        .rounded(RADIUS_SMALL)
        .border_1()
        .text_size(TEXT_META)
        .whitespace_nowrap()
        .cursor_pointer()
        .border_color(gpui::transparent_black())
        .when(lifted, |t| {
            t.bg(theme.raised).border_color(theme.border_strong).child(
                div().absolute().top(px(0.)).left(px(0.)).size_full().rounded(px(7.)).border_t_1().border_color(theme.highlight_soft),
            )
        })
        .when(active, |t| t.text_color(theme.foreground))
        .when(!active, |t| t.text_color(theme.text_secondary).hover(move |s| s.text_color(hover)))
        .child(div().font_weight(FontWeight::MEDIUM).child(label))
        .child(div().text_color(if active { theme.text_secondary } else { theme.text_faint }).child(count.to_string()))
}

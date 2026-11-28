use std::path::Path;

use gpui::{AnyElement, ClipboardItem, Context, Div, SharedString, Stateful, div, prelude::*, px};
use metadata_here::{AiVerdict, C2paStatus, Category, Entry, FileInspection, Status};

use super::controls::{ButtonKind, badge, button, card_header, file_icon, heading, icon, meta_text, section_head, split_pill};
use super::dither::{Dither, Field};
use super::theme::*;
use super::workspace::Workspace;
use crate::pipeline::CleanOutcome;
use crate::state::{Row, RowState, human_size};

const DETAIL_WIDTH: f32 = 380.;
const KEY_WIDTH: f32 = 120.;

impl Workspace {
    pub(super) fn render_detail(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let mut content: Vec<AnyElement> = Vec::new();
        let head = match self.files.active() {
            None => card_header("Nothing selected", "Select a file to see every field it carries.", theme),
            Some(row) => {
                content.push(file_actions(row, theme, cx).into_any_element());
                if let RowState::Failed(reason) = &row.state {
                    content.push(
                        div()
                            .p(SP_3)
                            .rounded(RADIUS_ITEM)
                            .border_1()
                            .border_color(theme.swatch.rose.edge)
                            .bg(theme.swatch.rose.wash)
                            .child(meta_text(reason.clone(), theme).text_color(theme.swatch.rose.ink))
                            .into_any_element(),
                    );
                }
                if let Some(outcome) = &row.outcome {
                    content.push(result_section(row, outcome, theme, cx).into_any_element());
                }
                if let Some(inspection) = &row.inspection {
                    content.push(provenance_section(inspection, theme).into_any_element());
                    content.extend(entry_groups(&inspection.entries, self.copied.as_deref(), theme, cx));
                }
                header(row, theme)
            }
        };

        // Sections are divided by hairlines, never boxed: no cards inside the card.
        let mut body: Vec<AnyElement> = Vec::new();
        for (ix, block) in content.into_iter().enumerate() {
            if ix > 0 {
                body.push(div().h(px(1.)).bg(theme.border).into_any_element());
            }
            body.push(block);
        }

        // Not a card: the sidebar is the window's own ground, running under and past the
        // files card to the window's right edge.
        div()
            .flex()
            .flex_col()
            .w(px(DETAIL_WIDTH))
            .flex_shrink_0()
            .h_full()
            .child(head)
            .child(div().id("detail-scroll").flex().flex_col().flex_1().min_h(px(0.)).gap(SP_4).p(SP_4).overflow_y_scroll().children(body))
    }

    /// Asks where to write the report of the selected file and writes it there.
    pub(super) fn save_report(&mut self, cx: &mut Context<Self>) {
        let Some(outcome) = self.files.active().and_then(|row| row.outcome.clone()) else { return };
        let directory = outcome.output.parent().map(Path::to_path_buf).unwrap_or_default();
        let picked = cx.prompt_for_new_path(&directory, Some(&report_file_name(&outcome.output)));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = picked.await else { return };
            let json = outcome.report.to_json();
            let written = cx.background_executor().spawn(async move { std::fs::write(&path, json).map(|()| path) }).await;
            let _ = this.update(cx, |workspace, cx| {
                workspace.notice = Some(
                    match written {
                        Ok(path) => format!("Report saved to {}", path.display()),
                        Err(error) => format!("Could not save the report: {error}"),
                    }
                    .into(),
                );
                cx.notify();
            });
        })
        .detach();
    }
}

/// What can be done with the file itself, always on top of the detail pane.
fn file_actions(row: &Row, theme: &Theme, cx: &mut Context<Workspace>) -> Div {
    let path = row.path.clone();
    let reveal = row.path.clone();
    let scan = row.path.clone();
    div()
        .flex()
        .flex_wrap()
        .gap(SP_2)
        .child(button(
            "open-file",
            "Open",
            ButtonKind::Outline,
            true,
            theme,
            cx.listener(move |this, _: &gpui::ClickEvent, _, cx| this.open_path(&path, cx)),
        ))
        .child(button(
            "reveal-original",
            "Show in folder",
            ButtonKind::Outline,
            true,
            theme,
            cx.listener(move |_, _: &gpui::ClickEvent, _, cx| cx.reveal_path(&reveal)),
        ))
        .child(button(
            "export-scan",
            "Export scan…",
            ButtonKind::Outline,
            row.inspection.is_some(),
            theme,
            cx.listener(move |this, _: &gpui::ClickEvent, _, cx| this.export_scan(vec![scan.clone()], cx)),
        ))
}

fn report_file_name(output: &Path) -> String {
    let stem = output.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "report".into());
    format!("{stem}.metadata-here-report.json")
}

/// A block of the detail pane; the pane draws the hairlines between blocks.
fn section(_theme: &Theme) -> Div {
    div().flex().flex_col().gap(SP_2)
}

/// The one boxed block: the clean result, tinted by the dither behind it.
fn result_box(theme: &Theme) -> Div {
    div().relative().flex().flex_col().gap(SP_2).p(SP_3).rounded(RADIUS_ITEM).border_1().border_color(theme.border).bg(theme.raised)
}

fn header(row: &Row, theme: &Theme) -> Div {
    // One line of plain facts: pills are for states, not for sizes.
    let facts = row
        .inspection
        .as_ref()
        .map(|inspection| {
            let fields = inspection.entries.len();
            format!(
                "{} · {} · {fields} {}",
                inspection.format.name(),
                human_size(inspection.size),
                if fields == 1 { "field" } else { "fields" }
            )
        })
        .unwrap_or_else(|| row.path.display().to_string());
    card_header(row.name.clone(), facts, theme).child(icon(file_icon(&row.path), 20., theme.accent)).flex_row_reverse().justify_end()
}

fn result_section(row: &Row, outcome: &CleanOutcome, theme: &Theme, cx: &mut Context<Workspace>) -> Div {
    let report = &outcome.report;
    let (status, tone) = row.status();
    let summary = match report.status {
        Status::Passed => format!("{} removed, nothing left in the copy", report.removed.len()),
        Status::Partial => format!("{} removed, {} still in the copy", report.removed.len(), report.remaining.len()),
    };
    let signature = match (&report.signature, outcome.verified) {
        (Some(_), true) => ("Report signature verified", theme.swatch.mint.ink),
        (Some(_), false) => ("Report signature does not verify", theme.swatch.rose.ink),
        (None, _) => ("Report is unsigned", theme.text_secondary),
    };
    let output = outcome.output.clone();
    let open_output = outcome.output.clone();

    result_box(theme)
        .overflow_hidden()
        .child(
            Dither::new(Field::glow((1.02, -0.1), 0.75), theme.swatch.mint.ink.opacity(0.22))
                .cell(3.)
                .round(RADIUS_ITEM_INNER)
                .element("result-dither"),
        )
        .child(div().flex().child(split_pill(status, summary, theme.status_swatch(tone), theme)))
        .child(
            div()
                .flex()
                .gap(SP_2)
                .child(button(
                    "open-copy",
                    "Open copy",
                    ButtonKind::Outline,
                    true,
                    theme,
                    cx.listener(move |this, _: &gpui::ClickEvent, _, cx| this.open_path(&open_output, cx)),
                ))
                .child(button(
                    "reveal",
                    "Show in folder",
                    ButtonKind::Outline,
                    true,
                    theme,
                    cx.listener(move |_, _: &gpui::ClickEvent, _, cx| cx.reveal_path(&output)),
                ))
                .child(button(
                    "save-report",
                    "Save report…",
                    ButtonKind::Outline,
                    true,
                    theme,
                    cx.listener(|this, _: &gpui::ClickEvent, _, cx| this.save_report(cx)),
                )),
        )
        .child(meta_text(signature.0, theme).text_color(signature.1))
        .child(meta_text(format!("Copy written to {}", outcome.output.display()), theme).text_color(theme.text_faint).truncate())
        .when_some(outcome.backup.clone(), |panel, backup| {
            panel.child(meta_text(format!("Original kept as {}", backup.display()), theme).text_color(theme.text_faint).truncate())
        })
        .when(!report.remaining.is_empty(), |panel| {
            panel.child(heading("Still in the copy")).children(report.remaining.iter().map(|entry| plain_entry(entry, theme, true)))
        })
        .when(!report.notes.is_empty(), |panel| {
            panel.child(heading("Handler notes")).children(report.notes.iter().map(|note| meta_text(note.clone(), theme)))
        })
}

fn provenance_section(inspection: &FileInspection, theme: &Theme) -> Div {
    let (verdict, swatch) = match inspection.ai.verdict {
        AiVerdict::Generated => ("AI-generated declared", theme.swatch.violet),
        AiVerdict::Edited => ("AI-edited declared", theme.swatch.violet),
        AiVerdict::NotDeclared => ("No AI involvement declared", theme.swatch.slate),
    };
    let c2pa = match inspection.ai.c2pa {
        C2paStatus::Present => "Content Credentials manifest present. Its signature is not validated.",
        C2paStatus::Absent => "No Content Credentials manifest.",
    };
    section(theme)
        .child(section_head("Provenance", c2pa, None, theme))
        .child(div().flex().child(badge(verdict, swatch, theme)))
        .child(meta_text(format!("Read with {}", inspection.readers.join(", ")), theme).text_color(theme.text_faint))
}

fn entry_groups(entries: &[Entry], copied: Option<&str>, theme: &Theme, cx: &mut Context<Workspace>) -> Vec<AnyElement> {
    let mut groups: Vec<AnyElement> = Vec::new();
    let mut counter = 0;
    for category in Category::ALL {
        let members: Vec<&Entry> = entries.iter().filter(|entry| entry.category == category).collect();
        if members.is_empty() {
            continue;
        }
        let count = members.len();
        let pill = badge(format!("{count} {}", if count == 1 { "field" } else { "fields" }), theme.category_swatch(category), theme);
        let mut group = section(theme).gap(SP_0).child(section_head(category.label(), blurb(category), Some(pill), theme).pb(SP_2));
        for entry in members {
            let key = entry.key();
            let value = entry.value.clone();
            let is_copied = copied == Some(key.as_str());
            let id: gpui::ElementId = (SharedString::from(key.clone()), counter).into();
            counter += 1;
            group = group.child(copy_row(entry, id, is_copied, theme).on_click(cx.listener(move |this, _: &gpui::ClickEvent, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(value.clone()));
                this.copied = Some(key.clone());
                cx.notify();
            })));
        }
        groups.push(group.into_any_element());
    }
    groups
}

fn copy_row(entry: &Entry, id: gpui::ElementId, copied: bool, theme: &Theme) -> Stateful<Div> {
    let hover = theme.hover;
    div()
        .id(id)
        .flex()
        .items_start()
        .gap(SP_2)
        .py(SP_1)
        .px(SP_2)
        .mx(px(-8.))
        .rounded(RADIUS_SMALL)
        .cursor_pointer()
        .hover(move |style| style.bg(hover))
        .child(
            div().w(px(KEY_WIDTH)).flex_shrink_0().text_size(TEXT_META).text_color(theme.text_faint).truncate().child(entry.name.clone()),
        )
        .child(
            div().flex_1().min_w(px(0.)).text_size(TEXT_BODY).text_color(theme.foreground).whitespace_normal().child(entry.value.clone()),
        )
        .when(copied, |row| row.child(meta_text("Copied", theme).text_color(theme.swatch.mint.ink)))
}

fn plain_entry(entry: &Entry, theme: &Theme, sensitive: bool) -> Div {
    div()
        .flex()
        .items_start()
        .gap(SP_2)
        .child(
            div().w(px(KEY_WIDTH)).flex_shrink_0().text_size(TEXT_META).text_color(theme.text_faint).truncate().child(entry.name.clone()),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .text_size(TEXT_BODY)
                .whitespace_normal()
                .when(sensitive, |value| value.text_color(theme.swatch.amber.ink))
                .child(entry.value.clone()),
        )
}

/// One line on what a group of fields gives away.
fn blurb(category: Category) -> &'static str {
    match category {
        Category::Location => "Where it was made",
        Category::Device => "What it was made with",
        Category::Author => "Who made or edited it",
        Category::Time => "When it was made and changed",
        Category::Software => "Which program wrote it",
        Category::Ai => "Generator labels and Content Credentials",
        Category::Description => "Titles, captions and keywords",
        Category::Thumbnail => "Small copies stored inside",
        Category::Embedded => "Files and scripts carried inside",
        Category::ColorProfile => "How colors are interpreted",
        Category::Orientation => "Which way up it is shown",
        Category::Other => "Technical fields with no clear group",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_names_follow_the_cleaned_copy() {
        assert_eq!(report_file_name(Path::new("C:/photos/a.clean.jpg")), "a.clean.metadata-here-report.json");
        assert_eq!(report_file_name(Path::new("/x/noext")), "noext.metadata-here-report.json");
    }
}

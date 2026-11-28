//! The dialog that explains a JSON file dropped on the app: a clean report is checked
//! (signature, and the file beside it), a scan export is summarised.

use std::path::{Path, PathBuf};

use gpui::{AnyElement, Context, Div, FontWeight, Hsla, SharedString, div, prelude::*, px};

use super::controls::{ButtonKind, badge, button, card, card_footer, heading, meta_text};
use super::motion;
use super::theme::*;
use super::workspace::{Workspace, plural};
use crate::analysis::{self, Document, FileMatch, ReportCheck, ScanSummary, SignatureState};
use crate::pipeline::Event;

/// How many files a scan summary lists before saying how many more there are.
const SCAN_ROWS: usize = 12;
const LABEL_WIDTH: f32 = 84.;

/// One JSON file, analyzed.
pub struct Analyzed {
    pub path: PathBuf,
    pub result: Result<Box<Document>, String>,
}

impl Workspace {
    pub(super) fn apply_analysis(&mut self, event: Event) {
        if let Event::Analyzed { path, result } = event {
            self.documents.retain(|d| d.path != path);
            self.documents.push(Analyzed { path, result });
        }
    }

    pub(super) fn render_documents(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let sections: Vec<AnyElement> =
            self.documents.iter().enumerate().map(|(ix, doc)| self.render_document(ix, doc, theme, cx)).collect();
        let count = self.documents.len();
        let panel = card(theme)
            .id("documents-dialog")
            .w(px(540.))
            .max_h(px(600.))
            .bg(theme.raised)
            .border_color(theme.border_strong)
            .shadow_lg()
            .occlude()
            .child(
                div()
                    .id("documents-scroll")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h(px(0.))
                    .gap(SP_4)
                    .p(SP_5)
                    .overflow_y_scroll()
                    .children(sections),
            )
            .child(card_footer(theme).px(SP_5).child(div().flex_1()).child(button(
                "documents-close",
                if count > 1 { "Close all" } else { "Close" },
                ButtonKind::Outline,
                true,
                theme,
                cx.listener(|this, _, _, cx| this.close_overlays(cx)),
            )));
        let scrim = div()
            .id("documents-scrim")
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
            .child(motion::scrim(scrim, "documents-scrim-in"))
            .child(motion::dialog(panel, "documents-dialog-in"))
    }

    fn render_document(&self, ix: usize, doc: &Analyzed, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let name = doc.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        match &doc.result {
            Err(reason) => block(theme)
                .child(heading(name))
                .child(meta_text(reason.clone(), theme).text_color(theme.swatch.rose.ink))
                .into_any_element(),
            Ok(document) => match document.as_ref() {
                Document::Report(check) => report_block(ix, &name, check, theme, cx),
                Document::Scan(scan) => scan_block(&name, scan, theme),
            },
        }
    }
}

fn block(_theme: &Theme) -> Div {
    div().flex().flex_col().gap(SP_2)
}

fn fact(label: &'static str, value: impl Into<SharedString>, color: Hsla, theme: &Theme) -> Div {
    div()
        .flex()
        .items_start()
        .gap(SP_3)
        .child(div().w(px(LABEL_WIDTH)).flex_shrink_0().text_size(TEXT_META).text_color(theme.text_faint).child(label))
        .child(div().flex_1().min_w(px(0.)).text_size(TEXT_BODY).text_color(color).whitespace_normal().child(value.into()))
}

fn short(hash: &str) -> String {
    hash.chars().take(16).collect::<String>() + "…"
}

fn report_block(ix: usize, name: &str, check: &ReportCheck, theme: &Theme, cx: &mut Context<Workspace>) -> AnyElement {
    let report = &check.report;
    let (verdict, tone) = if check.is_sound() {
        ("Report is intact", theme.swatch.mint)
    } else if matches!(check.signature, SignatureState::Invalid) || matches!(check.file, FileMatch::Differs(_)) {
        ("Do not rely on this report", theme.swatch.rose)
    } else {
        ("Report cannot be fully checked", theme.swatch.amber)
    };
    let signature = match &check.signature {
        SignatureState::Valid { key } => (format!("Valid, signed with key {}", short(key)), theme.swatch.mint.ink),
        SignatureState::Invalid => ("Invalid: the report was changed after it was signed".to_string(), theme.swatch.rose.ink),
        SignatureState::Missing => ("Not signed".to_string(), theme.text_secondary),
    };
    let (file, file_color, file_path) = match &check.file {
        FileMatch::CleanedCopy(path) => (format!("{} matches the report", report.output.name), theme.swatch.mint.ink, Some(path.clone())),
        FileMatch::Original(path) => {
            (format!("{} is the original, not the cleaned copy", report.output.name), theme.swatch.amber.ink, Some(path.clone()))
        }
        FileMatch::Differs(path) => {
            (format!("{} does not match: it changed after cleaning", report.output.name), theme.swatch.rose.ink, Some(path.clone()))
        }
        FileMatch::NotFound => (format!("{} is not next to the report", report.output.name), theme.text_secondary, None),
    };
    let result = match report.status {
        metadata_here::Status::Passed => {
            format!("{}, {} removed, nothing left", analysis::status_label(report.status), report.removed.len())
        }
        metadata_here::Status::Partial => format!(
            "{}, {} removed, {} still in the copy",
            analysis::status_label(report.status),
            report.removed.len(),
            report.remaining.len()
        ),
    };
    let removed: Vec<String> = report.removed.iter().take(8).map(|e| e.key()).collect();
    let more = report.removed.len().saturating_sub(removed.len());

    block(theme)
        .child(
            div()
                .flex()
                .items_center()
                .gap(SP_2)
                .child(heading(format!("Report for {}", report.input.name)))
                .child(badge(verdict, tone, theme)),
        )
        .child(meta_text(name.to_string(), theme).text_color(theme.text_faint))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(SP_2)
                .mt(SP_2)
                .child(fact("Signature", signature.0, signature.1, theme))
                .child(fact("File", file, file_color, theme))
                .child(fact("Result", result, theme.foreground, theme))
                .child(fact("Format", report.format.name(), theme.foreground, theme))
                .child(fact("Cleaned", report.created_at.format("%Y-%m-%d %H:%M UTC").to_string(), theme.foreground, theme))
                .child(fact("Read again by", report.verification.readers.join(", "), theme.foreground, theme))
                .child(fact("Original", short(&report.input.sha256), theme.text_secondary, theme))
                .child(fact("Cleaned copy", short(&report.output.sha256), theme.text_secondary, theme))
                .when(!removed.is_empty(), |facts| {
                    facts.child(fact(
                        "Removed",
                        format!("{}{}", removed.join(", "), if more > 0 { format!(" and {more} more") } else { String::new() }),
                        theme.text_secondary,
                        theme,
                    ))
                }),
        )
        .when_some(file_path, |block, path| {
            let reveal = path.clone();
            block.child(
                div()
                    .flex()
                    .gap(SP_2)
                    .mt(SP_2)
                    .child(button(("report-open", ix), "Open file", ButtonKind::Outline, true, theme, {
                        cx.listener(move |this, _, _, cx| this.open_path(&path, cx))
                    }))
                    .child(button(("report-reveal", ix), "Show in folder", ButtonKind::Outline, true, theme, {
                        cx.listener(move |_, _, _, cx| cx.reveal_path(&reveal))
                    })),
            )
        })
        .into_any_element()
}

fn scan_block(name: &str, scan: &ScanSummary, theme: &Theme) -> AnyElement {
    let total = scan.files.len();
    let with = scan.with_findings();
    let unreadable = scan.unreadable();
    let summary = format!(
        "{total} {} · {with} with findings{}",
        plural(total, "file", "files"),
        if unreadable > 0 { format!(" · {unreadable} could not be read") } else { String::new() }
    );
    let rows = scan.files.iter().take(SCAN_ROWS).map(|file| {
        let right = div().flex().flex_wrap().justify_end().gap(SP_1);
        let right = match &file.error {
            Some(error) => right.child(meta_text(error.clone(), theme).text_color(theme.swatch.rose.ink)),
            None => right
                .children(
                    file.findings
                        .iter()
                        .map(|(category, count)| badge(format!("{} {count}", category.label()), theme.category_swatch(*category), theme)),
                )
                .when(file.findings.is_empty() && !file.ai_declared, |r| {
                    r.child(meta_text("Nothing sensitive", theme).text_color(theme.text_faint))
                }),
        };
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(SP_3)
            .min_h(px(32.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w(px(0.))
                    .child(div().truncate().font_weight(FontWeight::MEDIUM).text_size(TEXT_BODY).child(file.name.clone()))
                    .when(file.error.is_none(), |c| {
                        c.child(
                            meta_text(format!("{} · {} {}", file.format, file.fields, plural(file.fields, "field", "fields")), theme)
                                .text_color(theme.text_faint),
                        )
                    }),
            )
            .child(right)
    });
    let rest = total.saturating_sub(SCAN_ROWS);
    block(theme)
        .child(heading("Scan export"))
        .child(meta_text(format!("{name} · {summary}"), theme).text_color(theme.text_faint))
        .child(div().flex().flex_col().gap(SP_1).mt(SP_2).children(rows))
        .when(rest > 0, |b| b.child(meta_text(format!("and {rest} more"), theme).text_color(theme.text_faint)))
        .into_any_element()
}

/// Splits dropped or picked paths into JSON files to analyze and everything else.
pub fn split_json(paths: Vec<PathBuf>) -> (Vec<PathBuf>, Vec<PathBuf>) {
    paths.into_iter().partition(|p| analysis::is_json(p) && Path::new(p).is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_files_are_split_from_the_rest() {
        let dir = tempfile::tempdir().unwrap();
        let json = dir.path().join("r.json");
        std::fs::write(&json, "{}").unwrap();
        let photo = dir.path().join("a.jpg");
        let (docs, rest) = split_json(vec![json.clone(), photo.clone(), dir.path().to_path_buf()]);
        assert_eq!(docs, vec![json]);
        assert_eq!(rest, vec![photo, dir.path().to_path_buf()]);
    }

    #[test]
    fn hashes_are_shortened() {
        assert_eq!(short("0123456789abcdef0123"), "0123456789abcdef…");
    }
}

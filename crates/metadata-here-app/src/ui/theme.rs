//! Design tokens. Colors live here and nowhere else.

use gpui::{Hsla, Pixels, px, rgb, rgba};
use metadata_here::Category;

use crate::state::Tone;

/// The bundled Geist (SIL OFL, see assets/fonts/OFL.txt), loaded in `lib.rs`.
pub const FONT: &str = "Geist";
/// Windows' own glyph font, for the caption buttons (minimize, maximize, close).
#[cfg(windows)]
pub const FONT_CAPTION: &str = "Segoe MDL2 Assets";

// Type scale. Two weights only: regular and medium.
pub const TEXT_META: Pixels = px(12.);
pub const TEXT_BODY: Pixels = px(13.);
pub const TEXT_TITLE: Pixels = px(15.);
pub const TEXT_DISPLAY: Pixels = px(30.);

// Spacing scale: every padding, gap and margin is one of these.
pub const SP_0: Pixels = px(2.);
pub const SP_1: Pixels = px(4.);
pub const SP_2: Pixels = px(8.);
pub const SP_3: Pixels = px(12.);
pub const SP_4: Pixels = px(16.);
pub const SP_5: Pixels = px(24.);

// Radius scale. A shape inside another takes the outer radius minus the gap between them.
// Pills and switches are fully round; everything you press or select is `RADIUS_ITEM`.
pub const RADIUS_SMALL: Pixels = px(8.);
pub const RADIUS_ITEM: Pixels = px(10.);
pub const RADIUS_CARD: Pixels = px(16.);
/// What a dither inside a bordered box is rounded to: its radius minus the 1 px border.
pub const RADIUS_CARD_INNER: f32 = 15.;
pub const RADIUS_ITEM_INNER: f32 = 9.;

// Sizes.
pub const CONTROL_HEIGHT: Pixels = px(32.);
pub const CONTROL_HEIGHT_SM: Pixels = px(28.);
pub const PILL_HEIGHT: Pixels = px(24.);
pub const ROW_HEIGHT: Pixels = px(48.);
pub const TITLEBAR_HEIGHT: Pixels = px(48.);

/// One tinted pill: `ink` is the label and dot, `wash` its fill, `edge` its hairline.
#[derive(Debug, Clone, Copy)]
pub struct Swatch {
    pub ink: Hsla,
    pub wash: Hsla,
    pub edge: Hsla,
}

impl Swatch {
    fn from_ink(ink: Hsla) -> Self {
        Self { ink, wash: ink.opacity(0.12), edge: ink.opacity(0.24) }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Swatches {
    pub mint: Swatch,
    pub sky: Swatch,
    pub violet: Swatch,
    pub lavender: Swatch,
    pub peach: Swatch,
    pub rose: Swatch,
    pub amber: Swatch,
    pub slate: Swatch,
}

#[derive(Debug, Clone, Copy)]
pub struct Theme {
    pub background: Hsla,
    pub surface: Hsla,
    pub raised: Hsla,
    /// Fill of a pill: a quiet lift off the surface, no outline.
    pub chip: Hsla,
    pub divider: Hsla,
    pub foreground: Hsla,
    pub text_secondary: Hsla,
    pub text_faint: Hsla,
    pub border: Hsla,
    pub border_strong: Hsla,
    pub hover: Hsla,
    /// The brand blue: primary buttons, the selection, the dither.
    pub primary: Hsla,
    pub primary_pressed: Hsla,
    pub on_primary: Hsla,
    /// The 1 px light catching the top edge of a raised control.
    pub highlight: Hsla,
    pub highlight_soft: Hsla,
    /// Fill of an outline control and of the segmented track.
    pub input: Hsla,
    pub input_hover: Hsla,
    /// The blue lifted for use as ink on dark: dither dots, switch on, links.
    pub accent: Hsla,
    pub selection: Hsla,
    /// The close caption button's hover, as Windows draws it.
    /// Only the Windows caption buttons read it.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub caption_close: Hsla,
    /// What dims the window behind a dialog.
    pub scrim: Hsla,
    pub swatch: Swatches,
}

impl Theme {
    /// metadata is dark only: one palette, whatever the system appearance is.
    pub fn new() -> Self {
        let primary: Hsla = rgb(0x4a6cf7).into();
        Self {
            background: rgb(0x0a0a0c).into(),
            surface: rgb(0x111114).into(),
            raised: rgb(0x1a1a1f).into(),
            chip: rgba(0xffffff10).into(),
            divider: rgba(0xffffff1f).into(),
            foreground: rgb(0xf2f2ef).into(),
            text_secondary: rgb(0xa8a8b2).into(),
            text_faint: rgb(0x7c7c88).into(),
            border: rgba(0xffffff12).into(),
            border_strong: rgba(0xffffff1f).into(),
            hover: rgba(0xffffff0a).into(),
            primary,
            primary_pressed: rgb(0x3f5ee0).into(),
            on_primary: rgb(0xffffff).into(),
            highlight: rgba(0xffffff29).into(),
            highlight_soft: rgba(0xffffff0f).into(),
            input: rgba(0xffffff08).into(),
            input_hover: rgba(0xffffff12).into(),
            accent: rgb(0x8ea2ff).into(),
            selection: primary.opacity(0.16),
            caption_close: rgb(0xc42b1c).into(),
            scrim: rgba(0x0000008c).into(),
            swatch: Swatches {
                mint: Swatch::from_ink(rgb(0x6ee7a8).into()),
                sky: Swatch::from_ink(rgb(0x7cc0ff).into()),
                violet: Swatch::from_ink(rgb(0xb79bff).into()),
                lavender: Swatch::from_ink(rgb(0x9aa8ff).into()),
                peach: Swatch::from_ink(rgb(0xffa86b).into()),
                rose: Swatch::from_ink(rgb(0xff8fa3).into()),
                amber: Swatch::from_ink(rgb(0xffc75e).into()),
                slate: Swatch::from_ink(rgb(0xa2a6b4).into()),
            },
        }
    }

    /// The pill a row's status is written in.
    pub fn status_swatch(&self, tone: Tone) -> Swatch {
        match tone {
            Tone::Positive => self.swatch.mint,
            Tone::Warning => self.swatch.amber,
            Tone::Negative => self.swatch.rose,
            Tone::Neutral => self.swatch.slate,
        }
    }

    /// The pill a finding category is written in.
    pub fn category_swatch(&self, category: Category) -> Swatch {
        match category {
            Category::Location => self.swatch.sky,
            Category::Device => self.swatch.lavender,
            Category::Author => self.swatch.peach,
            Category::Ai => self.swatch.violet,
            Category::Time | Category::Software => self.swatch.amber,
            _ => self.swatch.slate,
        }
    }
}

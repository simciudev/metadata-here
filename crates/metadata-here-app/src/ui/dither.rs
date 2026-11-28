//! Ordered dithering, after dithercn: a field returns a tone from 0 (paper) to
//! 1 (ink) at every point of a box, and a Bayer screen decides which cells carry
//! ink. Dots are painted straight onto the window, so the texture needs no
//! shader, and it never animates, which also satisfies a reduced-motion
//! preference by design.

use gpui::{BorderStyle, Bounds, Corners, Edges, Hsla, Pixels, Point, canvas, div, point, prelude::*, px, quad, size, transparent_black};

/// The Bayer 4×4 screen: the classic ordered-dither threshold matrix.
const BAYER: [[u8; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];

/// The most cells one field will consider. Larger boxes get a coarser screen,
/// which keeps a full-window field to a few thousand quads.
const MAX_CELLS: f32 = 16000.;

/// What the screen draws: a tone from 0 (paper) to 1 (ink) at every point.
/// `u` and `v` run 0..1 over the box, `v` from the top.
#[derive(Debug, Clone, Copy)]
pub enum Field {
    /// A soft round light at `at` (fractions of width and height), reaching `spread` box heights.
    Glow { at: (f32, f32), spread: f32 },
    /// Swells under a horizon: layered sine bands that thin out upward.
    Swell { phase: f32 },
}

impl Field {
    /// A soft round light.
    pub fn glow(at: (f32, f32), spread: f32) -> Self {
        Self::Glow { at, spread }
    }

    pub fn swell(phase: f32) -> Self {
        Self::Swell { phase }
    }

    fn tone(&self, u: f32, v: f32, aspect: f32) -> f32 {
        match *self {
            Self::Glow { at, spread } => {
                let dx = (u - at.0) * aspect;
                let dy = v - at.1;
                let distance = (dx * dx + dy * dy).sqrt() / spread.max(0.001);
                (-(distance * distance) * 1.8).exp().clamp(0., 1.)
            }
            Self::Swell { phase } => {
                let wave = 0.5 + 0.22 * (u * aspect * 4.2 + phase).sin() + 0.12 * (u * aspect * 9.0 - phase * 1.7 + v * 5.).sin();
                let depth = ((v - (1. - wave * 0.8)) * 3.2).clamp(0., 1.);
                depth.powf(1.5) * 0.7
            }
        }
    }
}

/// A dither: where the light is, what colour it is drawn in and how fine the screen is.
#[derive(Debug, Clone, Copy)]
pub struct Dither {
    pub field: Field,
    pub ink: Hsla,
    /// Screen pitch in points, before density compensation.
    pub cell: f32,
    /// Corner radius of the box it fills; cells outside the rounded corners are left blank.
    pub round: f32,
}

impl Dither {
    pub fn new(field: Field, ink: Hsla) -> Self {
        Self { field, ink, cell: 4., round: 0. }
    }

    pub fn cell(mut self, cell: f32) -> Self {
        self.cell = cell;
        self
    }

    pub fn round(mut self, radius: f32) -> Self {
        self.round = radius;
        self
    }

    /// Fills its positioned parent with the field. Content goes in a sibling above it.
    pub fn element(self, id: &'static str) -> gpui::Stateful<gpui::Div> {
        div().id(id).absolute().top(px(0.)).left(px(0.)).size_full().overflow_hidden().child(
            canvas(
                move |bounds, window, _cx| plan(bounds, self, window.scale_factor()),
                move |_bounds, dots: Vec<Dot>, window, _cx| {
                    for dot in dots {
                        window.paint_quad(quad(
                            Bounds { origin: dot.origin, size: size(dot.side, dot.side) },
                            Corners::default(),
                            dot.ink,
                            Edges::default(),
                            transparent_black(),
                            BorderStyle::default(),
                        ));
                    }
                },
            )
            .size_full(),
        )
    }
}

struct Dot {
    origin: Point<Pixels>,
    side: Pixels,
    ink: Hsla,
}

/// Whether a point lies in the part of a corner that a rounded box cuts away.
fn outside_corner(x: f32, y: f32, width: f32, height: f32, radius: f32) -> bool {
    if radius <= 0. {
        return false;
    }
    let cx = if x < radius {
        radius
    } else if x > width - radius {
        width - radius
    } else {
        return false;
    };
    let cy = if y < radius {
        radius
    } else if y > height - radius {
        height - radius
    } else {
        return false;
    };
    (x - cx).hypot(y - cy) > radius
}

/// Turns the field into the dots that will be painted, snapped to whole device pixels.
fn plan(bounds: Bounds<Pixels>, dither: Dither, scale: f32) -> Vec<Dot> {
    let width = f32::from(bounds.size.width);
    let height = f32::from(bounds.size.height);
    if width < 1. || height < 1. {
        return Vec::new();
    }
    let snap = |value: f32| (value * scale).round() / scale;
    let cell = dither.cell.max((width * height / MAX_CELLS).sqrt());
    let cols = (width / cell).ceil().max(1.) as usize;
    let rows = (height / cell).ceil().max(1.) as usize;
    let aspect = width / height;
    let base = dither.ink.a;
    let mut dots = Vec::new();
    for row in 0..rows {
        for col in 0..cols {
            let u = (col as f32 + 0.5) / cols as f32;
            let v = (row as f32 + 0.5) / rows as f32;
            if outside_corner(col as f32 * cell + cell / 2., row as f32 * cell + cell / 2., width, height, dither.round) {
                continue;
            }
            let tone = dither.field.tone(u, v, aspect);
            let threshold = (BAYER[row % 4][col % 4] as f32 + 0.5) / 16.;
            if tone <= threshold {
                continue;
            }
            // Dense regions swell into solid ink, sparse ones stay grain.
            let side = cell * (0.4 + 0.6 * tone);
            let inset = (cell - side) / 2.;
            dots.push(Dot {
                origin: point(
                    px(snap(f32::from(bounds.origin.x) + col as f32 * cell + inset)),
                    px(snap(f32::from(bounds.origin.y) + row as f32 * cell + inset)),
                ),
                side: px(snap(side).max(1. / scale)),
                ink: dither.ink.opacity(base * (0.45 + 0.55 * tone)),
            });
        }
    }
    dots
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field_dots(field: Field, width: f32, height: f32) -> usize {
        plan(Bounds { origin: point(px(0.), px(0.)), size: size(px(width), px(height)) }, Dither::new(field, gpui::black()), 1.).len()
    }

    #[test]
    fn the_field_peaks_at_its_light_and_empties_at_the_edges() {
        let field = Field::glow((0.5, 0.5), 0.3);
        assert!(field.tone(0.5, 0.5, 1.) > 0.95);
        assert!(field.tone(0., 0., 1.) < 0.01);
        assert!(field.tone(0.5, 0.5, 1.) > field.tone(0.5, 0.2, 1.));
    }

    #[test]
    fn a_bigger_box_is_screened_more_coarsely_but_still_capped() {
        let small = field_dots(Field::glow((0.5, 0.5), 0.4), 320., 200.);
        let large = field_dots(Field::glow((0.5, 0.5), 0.4), 1600., 1000.);
        assert!(small > 0);
        assert!(large as f32 <= MAX_CELLS * 0.6, "{large} dots");
    }
}

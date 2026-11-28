//! Motion tokens, after Emil Kowalski's rules. What moves, and why:
//!
//! - The empty screen's entrance: seen once per launch, so it may take a little time
//!   (300 ms, 50 ms apart). Purpose: the screen arrives instead of popping in.
//! - The settings popover: opened occasionally; 160 ms, opacity and a 4 pt drop toward
//!   where it hangs from. Closing is instant: Escape is a keyboard action.
//! - The clean dialog: occasional, 200 ms, scrim fade and a 6 pt rise. Closes instantly.
//! - Opening a folder works like an accordion: the space under it grows over 240 ms,
//!   revealing its rows top to bottom while everything below slides down; closing shrinks
//!   it back in 180 ms (exit faster than entrance). The chevron turns with it. Purpose:
//!   spatial consistency, the rows come out of the folder and go back into it.
//! - Adding files or a folder: the new rows grow in the same way, as one band over the
//!   whole batch, 320 ms. The list makes room instead of jumping.
//! - Switching the filter: the active tab's background slides to the new tab, 220 ms
//!   ease-in-out (it moves on screen), and the new rows fade in over 160 ms.
//! - A working status breathes until the work is done. Purpose: state.
//!
//! Selecting files, hovering rows and pressing buttons do not animate: they happen
//! tens of times a minute, often from the keyboard. With the system's animation
//! effects off, everything simply appears.

use std::time::Duration;

use gpui::{Animation, AnimationExt, ElementId, IntoElement, Pixels, Styled, px};

pub const ENTER: Duration = Duration::from_millis(300);
pub const STAGGER_MS: u64 = 50;
pub const POPOVER: Duration = Duration::from_millis(160);

/// True when the user turned animation effects off (Windows: Settings, Accessibility).
pub fn reduced() -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW};
        let mut enabled: i32 = 1;
        // SAFETY: the pointer is to a live i32, which is what this query writes.
        let ok = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&mut enabled as *mut i32).cast(), 0) };
        ok != 0 && enabled == 0
    }
    #[cfg(not(windows))]
    {
        false
    }
}

pub const FOLD_OPEN: Duration = Duration::from_millis(240);
pub const FOLD_CLOSE: Duration = Duration::from_millis(180);
pub const ARRIVE: Duration = Duration::from_millis(320);
pub const TAB_SLIDE: Duration = Duration::from_millis(220);
pub const FILTER_FADE: Duration = Duration::from_millis(160);

/// Whether something that started at `at` is still inside a `window`-long animation.
/// Rows of a uniform list are rebuilt as they scroll into view; checking the clock keeps
/// a row from replaying its entrance when it is scrolled back to.
pub fn running(at: std::time::Instant, window: Duration) -> bool {
    !reduced() && at.elapsed() < window
}

/// How far along an animation that started at `at` is, eased out; 1 when it is over.
pub fn progress(at: std::time::Instant, duration: Duration) -> f32 {
    ease_out((at.elapsed().as_secs_f32() / duration.as_secs_f32()).clamp(0., 1.))
}

/// `cubic-bezier(0.77, 0, 0.175, 1)`: for something moving across the screen.
pub fn ease_in_out(t: f32) -> f32 {
    cubic_bezier(0.77, 0., 0.175, 1., t)
}

/// `cubic-bezier(0.23, 1, 0.32, 1)`: the strong ease-out for anything entering.
pub fn ease_out(t: f32) -> f32 {
    cubic_bezier(0.23, 1., 0.32, 1., t)
}

/// Solves a CSS cubic-bezier timing function for progress `t` (Newton, then bisection).
fn cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    let curve = |a: f32, b: f32, s: f32| 3. * a * s * (1. - s).powi(2) + 3. * b * s * s * (1. - s) + s.powi(3);
    let slope = |a: f32, b: f32, s: f32| 3. * a * (1. - s).powi(2) + 6. * (b - a) * s * (1. - s) + 3. * (1. - b) * s * s;
    let mut s = t;
    for _ in 0..8 {
        let error = curve(x1, x2, s) - t;
        let d = slope(x1, x2, s);
        if error.abs() < 1e-5 || d.abs() < 1e-6 {
            break;
        }
        s = (s - error / d).clamp(0., 1.);
    }
    if (curve(x1, x2, s) - t).abs() > 1e-3 {
        let (mut low, mut high) = (0., 1.);
        for _ in 0..24 {
            s = (low + high) / 2.;
            if curve(x1, x2, s) < t { low = s } else { high = s }
        }
    }
    curve(y1, y2, s)
}

/// Fades an element in while it rises `rise` points, `index` steps into a stagger.
pub fn enter<E: IntoElement + Styled + 'static>(element: E, id: impl Into<ElementId>, index: u64, rise: f32) -> gpui::AnyElement {
    if reduced() {
        return element.into_any_element();
    }
    let delay = Duration::from_millis(index * STAGGER_MS);
    let total = ENTER + delay;
    let start = delay.as_secs_f32() / total.as_secs_f32();
    element
        .with_animation(
            id,
            Animation::new(total).with_easing(move |t| ease_out(((t - start) / (1. - start)).clamp(0., 1.))),
            move |element, p| element.opacity(p).relative().top(px(rise * (1. - p))),
        )
        .into_any_element()
}

/// Opens an absolutely placed popover that hangs `top` below its anchor.
pub fn popover<E: IntoElement + Styled + 'static>(element: E, id: impl Into<ElementId>, top: Pixels) -> gpui::AnyElement {
    if reduced() {
        return element.top(top).into_any_element();
    }
    element
        .with_animation(id, Animation::new(POPOVER).with_easing(ease_out), move |element, p| {
            element.opacity(p).top(top - px(4. * (1. - p)))
        })
        .into_any_element()
}

/// A slow breathing opacity for something that is working. Constant motion, so linear in time.
pub fn breathe<E: IntoElement + Styled + 'static>(element: E, id: impl Into<ElementId>) -> gpui::AnyElement {
    if reduced() {
        return element.into_any_element();
    }
    element
        .with_animation(
            id,
            Animation::new(Duration::from_millis(1400)).repeat().with_easing(gpui::pulsating_between(0.4, 1.)),
            |element, opacity| element.opacity(opacity),
        )
        .into_any_element()
}

/// A dialog's open: 200 ms, the scrim fades while the panel fades and rises 6 pt.
/// GPUI has no transforms, so the rise stands in for the 0.96 scale Emil uses for modals.
pub const DIALOG: Duration = Duration::from_millis(200);

pub fn scrim<E: IntoElement + Styled + 'static>(element: E, id: impl Into<ElementId>) -> gpui::AnyElement {
    if reduced() {
        return element.into_any_element();
    }
    element.with_animation(id, Animation::new(DIALOG).with_easing(ease_out), |element, p| element.opacity(p)).into_any_element()
}

pub fn dialog<E: IntoElement + Styled + 'static>(element: E, id: impl Into<ElementId>) -> gpui::AnyElement {
    if reduced() {
        return element.into_any_element();
    }
    element
        .with_animation(id, Animation::new(DIALOG).with_easing(ease_out), |element, p| element.opacity(p).relative().top(px(6. * (1. - p))))
        .into_any_element()
}

/// Opacity only, from 0, for content that was swapped in place.
pub fn fade_in<E: IntoElement + Styled + 'static>(element: E, id: impl Into<ElementId>, duration: Duration) -> gpui::AnyElement {
    element.with_animation(id, Animation::new(duration).with_easing(ease_out), |element, p| element.opacity(p)).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ease_out_starts_fast_and_lands_on_one() {
        assert_eq!(ease_out(0.), 0.);
        assert!((ease_out(1.) - 1.).abs() < 1e-4);
        assert!(ease_out(0.25) > 0.6, "{}", ease_out(0.25));
        assert!(ease_out(0.5) < ease_out(0.6));
    }
}

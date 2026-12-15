//! Editor widgets drawn from rectangles and the 6 by 8 pixel font.
//! A widget takes a rectangle and its state and pushes paints.

use genos_ui::{Paint, Rect};

pub(crate) const PANEL: [f32; 3] = [0.16, 0.16, 0.17];
pub(crate) const TITLE: [f32; 3] = [0.22, 0.22, 0.24];
pub(crate) const TEXT: [f32; 3] = [0.86, 0.86, 0.84];
pub(crate) const DIM: [f32; 3] = [0.55, 0.55, 0.55];
pub(crate) const SELECT: [f32; 3] = [0.18, 0.36, 0.62];
pub(crate) const BUTTON: [f32; 3] = [0.28, 0.28, 0.31];
/// A control under the pointer.
pub(crate) const HOT: [f32; 3] = [0.36, 0.36, 0.40];
/// The inset behind a value: a dropdown box, a slider rail, a check box.
pub(crate) const FIELD: [f32; 3] = [0.10, 0.10, 0.11];
pub(crate) const EDGE: [f32; 3] = [0.34, 0.34, 0.38];
/// Height of one row in a panel, in pixels.
pub(crate) const ROW_H: f32 = 20.0;
/// Text scale over the 6 by 8 pixel font.
pub(crate) const SCALE: f32 = 2.0;
pub(crate) const ADVANCE: f32 = 6.0 * SCALE;
/// Text height at [`SCALE`].
pub(crate) const GLYPH_H: f32 = 8.0 * SCALE;

/// A count as pixels. A count past `u16::MAX` saturates.
pub(crate) fn px(count: usize) -> f32 {
    u16::try_from(count).map_or(f32::from(u16::MAX), f32::from)
}

pub(crate) fn text_width(text: &str) -> f32 {
    px(text.chars().count()) * ADVANCE
}

/// `label` with its top left at `(x, y)`, cut at `clip` pixels wide.
pub(crate) fn text(out: &mut Vec<Paint>, label: &str, x: f32, y: f32, color: [f32; 3], clip: f32) {
    let mut shown = String::new();
    let mut width = 0.0;
    for ch in label.chars() {
        if width + ADVANCE > clip {
            break;
        }
        shown.push(ch);
        width += ADVANCE;
    }
    let (paints, _) = genos_ui::small_text(&shown, 0.0, 0.0, color);
    out.extend(paints.into_iter().map(|p| Paint {
        x: x + p.x * SCALE,
        y: y + p.y * SCALE,
        w: p.w * SCALE,
        h: p.h * SCALE,
        color: p.color,
        alpha: p.alpha,
    }));
}

pub(crate) fn fill(out: &mut Vec<Paint>, rect: Rect, color: [f32; 3]) {
    if rect.w > 0.0 && rect.h > 0.0 {
        out.push(Paint {
            x: rect.x,
            y: rect.y,
            w: rect.w,
            h: rect.h,
            color,
            alpha: 1.0,
        });
    }
}

const THUMB_W: f32 = 8.0;

/// Where the thumb's centre stands on `track` at `share` (0 to 1).
pub(crate) fn thumb_centre(track: Rect, share: f32) -> f32 {
    track.x + THUMB_W * 0.5 + share.clamp(0.0, 1.0) * (track.w - THUMB_W).max(0.0)
}

/// The share (0 to 1) of `track` a pointer at `x` is on.
pub(crate) fn share_at(track: Rect, x: f32) -> f32 {
    ((x - track.x - THUMB_W * 0.5) / (track.w - THUMB_W).max(1.0)).clamp(0.0, 1.0)
}

/// A slider rail with its thumb. `notches` marks each named step.
pub(crate) fn slider(out: &mut Vec<Paint>, track: Rect, share: f32, notches: &[f32], hot: bool) {
    let mid = track.y + (track.h * 0.5).floor();
    let rail = Rect { x: track.x, y: mid - 2.0, w: track.w, h: 4.0 };
    fill(out, rail, FIELD);
    let centre = thumb_centre(track, share);
    fill(out, Rect { x: track.x, y: mid - 2.0, w: (centre - track.x).max(0.0), h: 4.0 }, SELECT);
    for notch in notches {
        let at = thumb_centre(track, *notch);
        fill(out, Rect { x: at - 1.0, y: mid - 5.0, w: 2.0, h: 10.0 }, EDGE);
    }
    let thumb = Rect { x: centre - THUMB_W * 0.5, y: track.y + 2.0, w: THUMB_W, h: (track.h - 4.0).max(0.0) };
    fill(out, thumb, if hot { TEXT } else { DIM });
}

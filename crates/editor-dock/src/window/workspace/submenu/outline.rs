use super::super::controls::Act;
use super::super::draw::{rect, Color, Frame, BG};
use super::super::Rect;
use std::ops::Range;

const RADIUS: f32 = 11.;

pub(super) fn joined(ui: &mut Frame<'_>, parent: Rect, child: Rect, shell: Range<usize>) {
    let border = Color::Rgb(ui.paints[shell.start].color);
    let start = shell.start;
    ui.paints.drain(shell);
    let controls = ui.paints.len() - start;
    let link = bridge(parent, child);
    if let Some(area) = link {
        ui.hits.push((area, Act::Block));
    }
    let parts = [parent, child, link.unwrap_or(parent)];
    let shadow = parts.map(|r| rect(r.x - 1., r.y - 1., r.w + 2., r.h + 3.));
    silhouette(ui, shadow, RADIUS + 1., border);
    let fill = ui.paints.len();
    silhouette(ui, parts, RADIUS, BG);
    let end = ui.paints.len();
    for area in [Some(child), link].into_iter().flatten() {
        for i in fill..end {
            let paint = ui.paints[i];
            let x = paint.x.max(area.x);
            let y = paint.y.max(area.y);
            let w = (paint.x + paint.w).min(area.x + area.w) - x;
            let h = (paint.y + paint.h).min(area.y + area.h) - y;
            ui.box_at(rect(x, y, w, h), BG);
        }
    }
    ui.paints[start..end].rotate_left(controls);
}

pub(super) fn bridge(a: Rect, b: Rect) -> Option<Rect> {
    let left = a.x.max(b.x);
    let right = (a.x + a.w).min(b.x + b.w);
    let top = a.y.max(b.y);
    let bottom = (a.y + a.h).min(b.y + b.h);
    if left >= right && top >= bottom {
        let end = (2. * RADIUS).min(a.h).min(b.h).min(b.w);
        let x = if b.x >= right { right } else { right - end };
        return Some(rect(
            x,
            bottom - end,
            left - right + end,
            top - bottom + 2. * end,
        ));
    }
    if left > right {
        return Some(rect(right, top, left - right, bottom - top));
    }
    if top > bottom {
        return Some(rect(left, bottom, right - left, top - bottom));
    }
    None
}

fn silhouette(ui: &mut Frame<'_>, parts: [Rect; 3], radius: f32, color: Color) {
    let [parent, child, link] = parts;
    let mut edges = [
        parent.y,
        parent.y + parent.h,
        child.y,
        child.y + child.h,
        link.y,
        link.y + link.h,
    ];
    edges.sort_unstable_by(f32::total_cmp);
    let mut bands: Vec<Rect> = Vec::with_capacity(5);
    for pair in edges.windows(2) {
        let (top, bottom) = (pair[0], pair[1]);
        if top >= bottom {
            continue;
        }
        let mut left = f32::INFINITY;
        let mut right = f32::NEG_INFINITY;
        for r in parts {
            if r.y <= top && r.y + r.h >= bottom {
                left = left.min(r.x);
                right = right.max(r.x + r.w);
            }
        }
        if let Some(last) = bands
            .last_mut()
            .filter(|r| (r.x - left).abs() < 0.5 && (r.x + r.w - right).abs() < 0.5)
        {
            last.h = bottom - last.y;
        } else {
            bands.push(rect(left, top, right - left, bottom - top));
        }
    }

    for (i, band) in bands.iter().enumerate() {
        let r = radius.min(band.h * 0.5).min(band.w * 0.5).floor();
        ui.box_at(rect(band.x, band.y + r, band.w, band.h - 2. * r), color);
        for (neighbor, y, step) in [
            (bands[..i].last(), band.y, 1.),
            (bands.get(i + 1), band.y + band.h - 1., -1.),
        ] {
            let (left, right) = neighbor.map_or((f32::INFINITY, f32::INFINITY), |n| {
                (n.x - band.x, band.x + band.w - n.x - n.w)
            });
            let mut row = 0.;
            while row < r {
                let x = corner(left, r, row);
                let w = band.w - x - corner(right, r, row);
                ui.box_at(rect(band.x + x, y + row * step, w, 1.), color);
                row += 1.;
            }
        }
    }
}

fn corner(step: f32, radius: f32, row: f32) -> f32 {
    let r = radius.min(step.abs() * 0.5);
    let dy = (r - row - 0.5).max(0.);
    step.signum() * (r - (r * r - dy * dy).sqrt()).round()
}

#[cfg(test)]
mod tests {
    use super::super::super::draw::Font;
    use super::{joined, rect, Act, Color, Frame};

    fn pixel(ui: &Frame<'_>, x: f32, y: f32) -> Option<[f32; 3]> {
        ui.paints
            .iter()
            .rev()
            .find(|p| rect(p.x, p.y, p.w, p.h).contains(x, y))
            .map(|p| p.color)
    }

    #[test]
    fn offset_menu_keeps_one_rounded_outline_and_covers_only_obscured_controls() {
        let font = Font::default();
        let bg = [0.1; 3];
        let control = [0.9; 3];
        for (x, visible) in [(100., bg), (120., control), (140., control)] {
            let mut ui = Frame::new(&font, [0., 0.], [bg; 8]);
            let parent = rect(20., 20., 100., 160.);
            ui.panel(parent);
            let shell = 0..ui.paints.len();
            ui.box_at(rect(40., 90., 76., 20.), Color::Rgb(control));
            ui.box_at(rect(100., 60., 8., 8.), Color::Rgb(control));
            joined(&mut ui, parent, rect(x, 60., 100., 80.), shell);

            assert_eq!(pixel(&ui, 50., 100.), Some(control));
            assert_eq!(pixel(&ui, 115., 100.), Some(visible));
            assert_eq!(pixel(&ui, 101., 61.), Some(visible));
            assert!((119_u16..155).all(|px| pixel(&ui, px.into(), 100.) == Some(bg)));
            assert_eq!(pixel(&ui, 121., 58.), Some(bg));
            assert_eq!(pixel(&ui, 140., 40.), None);
            assert_eq!(pixel(&ui, x + 99., 60.), None);
            assert!(pixel(&ui, x + 50., 59.).is_some_and(|c| c[0] < bg[0]));
            if x > 120. {
                assert!(ui
                    .hits
                    .iter()
                    .any(|(area, act)| { matches!(act, Act::Block) && area.contains(130., 100.) }));
            }
        }
    }

    #[test]
    fn vertical_and_diagonal_gaps_keep_a_solid_bridge_and_round_exposed_corners() {
        let font = Font::default();
        let bg = [0.1; 3];
        for (child_x, bridge_x) in [(50., 100.), (190., 180.)] {
            let mut ui = Frame::new(&font, [0., 0.], [bg; 8]);
            let parent = rect(20., 20., 150., 100.);
            ui.panel(parent);
            let shell = 0..ui.paints.len();
            joined(&mut ui, parent, rect(child_x, 160., 80., 60.), shell);
            assert_eq!(pixel(&ui, 20., 119.), None);
            assert!((115_u16..170).all(|y| pixel(&ui, bridge_x, y.into()) == Some(bg)));
            assert!(ui
                .hits
                .iter()
                .any(|(r, a)| matches!(a, Act::Block) && r.contains(bridge_x, 140.)));
        }
    }
}

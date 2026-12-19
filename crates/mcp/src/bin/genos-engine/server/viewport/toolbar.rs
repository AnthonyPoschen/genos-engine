//! Float over the picture at the workspace's default inset. Hit testing
//! uses the painted panel, so the rest of the top edge stays interactive.
use genos_render::ScreenRect;

#[derive(Clone, Copy)]
pub(super) enum Action {
    Play,
    Save,
    Undo,
    Ask,
    Panel,
}

const GAP: f32 = 14.;
const DARK: [f32; 3] = [0.009, 0.016, 0.022];
const LIGHT: [f32; 3] = [0.89, 0.95, 0.96];
const MINT: [f32; 3] = [0.20, 0.78, 0.62];

fn right(width: f32) -> f32 {
    (width - GAP).min(GAP + 320.)
}

pub(super) fn hit(width: f32, x: f32, y: f32) -> Option<Action> {
    let end = right(width);
    if !(GAP..end).contains(&x) || !(GAP..GAP + 44.).contains(&y) {
        return None;
    }
    Some(if x >= end - 76. {
        Action::Play
    } else if x >= end - 152. {
        Action::Ask
    } else {
        Action::Panel
    })
}

fn text(rects: &mut Vec<ScreenRect>, line: &str, x: f32, y: f32, color: [f32; 3]) {
    let (marks, _) = genos_ui::small_text(line, x, y, color);
    rects.extend(marks.into_iter().map(|p| ScreenRect {
        x: p.x,
        y: p.y,
        w: p.w,
        h: p.h,
        color: p.color,
    }));
}

fn clipped(line: &str, space: f32) -> String {
    let mut x = 0.;
    line.chars()
        .take_while(|_| {
            x += 8.;
            x <= space
        })
        .collect()
}

fn panel(rects: &mut Vec<ScreenRect>, x: f32, y: f32, w: f32, h: f32, color: [f32; 3]) {
    for (offset, inset) in [(0., 5.), (1., 3.), (2., 2.), (3., 1.)] {
        for top in [y + offset, y + h - 1. - offset] {
            rects.push(ScreenRect {
                x: x + inset,
                y: top,
                w: w - 2. * inset,
                h: 1.,
                color,
            });
        }
    }
    rects.push(ScreenRect {
        x,
        y: y + 4.,
        w,
        h: h - 8.,
        color,
    });
}

pub(super) fn toolbar(
    width: f32,
    label: &str,
    notice: Option<&str>,
    draft: Option<&str>,
    (queued, listeners): (usize, usize),
) -> Vec<ScreenRect> {
    let end = right(width);
    let mut rects = Vec::new();
    panel(&mut rects, GAP, GAP, end - GAP, 44., DARK);
    if end > 220. {
        for (dy, w) in [(0., 16.), (5., 10.), (10., 16.)] {
            rects.push(ScreenRect {
                x: 27.,
                y: 30. + dy,
                w,
                h: 2.,
                color: MINT,
            });
        }
        rects.push(ScreenRect {
            x: 27.,
            y: 31.,
            w: 2.,
            h: 10.,
            color: MINT,
        });
        rects.push(ScreenRect {
            x: 41.,
            y: 35.,
            w: 2.,
            h: 6.,
            color: MINT,
        });
        text(&mut rects, &clipped(label, end - 210.), 54., 32., LIGHT);
    }
    let ask = if queued > 0 {
        format!("Ask {queued}")
    } else {
        "Ask".into()
    };
    text(
        &mut rects,
        &ask,
        end - if queued > 0 { 136. } else { 122. },
        32.,
        if queued > 0 || draft.is_some() {
            MINT
        } else {
            LIGHT
        },
    );
    panel(&mut rects, end - 73., 20., 67., 32., MINT);
    text(&mut rects, "Play", end - 55., 32., DARK);
    let card = (width - 2. * GAP).min(434.);
    if let Some(line) = draft {
        panel(&mut rects, GAP, 68., card, 66., DARK);
        let tail: String = clipped(&line.chars().rev().collect::<String>(), card - 42.)
            .chars()
            .rev()
            .collect();
        text(&mut rects, &format!("{tail}_"), 28., 83., LIGHT);
        text(
            &mut rects,
            &clipped(
                &format!("Enter to queue    Esc to cancel    {listeners} listening"),
                card - 24.,
            ),
            28.,
            111.,
            MINT,
        );
    }
    if let Some(msg) = notice {
        let y = if draft.is_some() { 144. } else { 68. };
        panel(&mut rects, GAP, y, card, 34., DARK);
        text(&mut rects, &clipped(msg, card - 24.), 28., y + 12., LIGHT);
    }
    rects
}

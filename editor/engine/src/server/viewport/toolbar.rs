use genos_render::ScreenRect;
use genos_ui::{Rect, WorkspaceFont};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Action {
    Play,
    Ask,
    Settings,
    Find,
    Panel,
}

pub(super) const GAP: f32 = 14.;
pub(super) type Color = [f32; 3];
pub(super) const DARK: Color = [0.009, 0.016, 0.022];
pub(super) const SOFT: Color = [0.022, 0.037, 0.05];
pub(super) const HOT: Color = [0.038, 0.066, 0.085];
pub(super) const LINE: Color = [0.054, 0.087, 0.106];
pub(super) const LIGHT: Color = [0.89, 0.95, 0.96];
pub(super) const MUTED: Color = [0.48, 0.59, 0.65];
pub(super) const MINT: Color = [0.20, 0.78, 0.62];

fn right(width: f32) -> f32 {
    (width - GAP).min(GAP + 360.)
}

pub(super) fn hit(width: f32, x: f32, y: f32) -> Option<Action> {
    let end = right(width);
    if !(GAP..end).contains(&x) || !(GAP..GAP + 44.).contains(&y) {
        return None;
    }
    Some(if x >= end - 76. {
        Action::Play
    } else if x >= end - 120. {
        Action::Settings
    } else if x >= end - 190. {
        Action::Ask
    } else if x < 55. {
        Action::Find
    } else {
        Action::Panel
    })
}

pub(super) struct Paint<'a> {
    pub font: &'a WorkspaceFont,
    pub rects: &'a mut Vec<ScreenRect>,
}
impl Paint<'_> {
    pub fn text(&mut self, x: f32, y: f32, w: f32, label: &str, fg: Color, bg: Color) {
        if w <= 0. {
            return;
        }
        self.font.paint(
            Rect {
                x: x.round(),
                y: (y - 8.).round(),
                w,
                h: 16.,
            },
            label,
            fg,
            bg,
            |p| {
                self.rects.push(ScreenRect {
                    x: p.x,
                    y: p.y,
                    w: p.w,
                    h: p.h,
                    color: p.color,
                });
            },
        );
    }
    pub fn fill(&mut self, x: f32, y: f32, w: f32, h: f32, color: Color) {
        if w > 0. && h > 0. {
            self.rects.push(ScreenRect { x, y, w, h, color });
        }
    }
    pub fn round(&mut self, x: f32, y: f32, w: f32, h: f32, color: Color) {
        for (offset, inset) in [(0., 5.), (1., 3.), (2., 2.), (3., 1.)] {
            for top in [y + offset, y + h - 1. - offset] {
                self.fill(x + inset, top, w - 2. * inset, 1., color);
            }
        }
        self.fill(x, y + 4., w, h - 8., color);
    }
    pub fn card(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.round(x - 1., y - 1., w + 2., h + 3., LINE);
        self.round(x, y, w, h, DARK);
    }
    pub fn message(&mut self, y: f32, width: f32, text: &str) {
        let lines = self.font.lines(text, width - 26.);
        let count = u8::try_from(lines.len().min(4)).unwrap_or(4);
        self.card(GAP, y, width, 16. + 20. * f32::from(count));
        for (line, i) in lines.into_iter().zip(0..count) {
            self.text(
                GAP + 13.,
                y + 18. + 20. * f32::from(i),
                width - 26.,
                line,
                LIGHT,
                DARK,
            );
        }
    }
    pub fn arrow(&mut self, x: f32, y: f32, dir: f32, color: Color) {
        for i in 0..=5u8 {
            let d = f32::from(i);
            for dy in [-d, d] {
                self.fill(x - dir * d, y + dy, 2., 2., color);
            }
        }
    }
}

pub(super) struct Toolbar<'a> {
    pub width: f32,
    pub label: &'a str,
    pub notice: Option<&'a str>,
    pub draft: Option<&'a str>,
    pub queue: (usize, usize),
    pub settings: bool,
    pub held: bool,
    pub hover: Option<Action>,
}
impl Toolbar<'_> {
    pub fn paint(&self, ui: &mut Paint<'_>) {
        let end = right(self.width);
        ui.card(GAP, GAP, end - GAP, 44.);
        if end > 248. {
            if self.hover == Some(Action::Find) {
                ui.round(19., 19., 32., 34., HOT);
            }
            for i in -6i8..=6 {
                let dx = f32::from(i);
                let dy = (36. - dx * dx).sqrt().round();
                for sign in [-1., 1.] {
                    ui.fill(33. + dx, 33. + sign * dy, 2., 2., MINT);
                    ui.fill(33. + sign * dy, 33. + dx, 2., 2., MINT);
                }
                if i >= 0 {
                    ui.fill(37. + dx, 37. + dx, 2., 2., MINT);
                }
            }
            ui.text(
                54.,
                36.,
                end - 250.,
                if self.hover == Some(Action::Find) {
                    "Find  Ctrl+F"
                } else {
                    self.label
                },
                LIGHT,
                DARK,
            );
        }
        let (queued, listeners) = self.queue;
        let ask = if queued > 0 {
            format!("Ask {queued}")
        } else {
            "Ask".into()
        };
        let ask_bg = if self.hover == Some(Action::Ask) || self.draft.is_some() {
            SOFT
        } else {
            DARK
        };
        ui.round(end - 190., 19., 69., 34., ask_bg);
        ui.text(
            end - 155. - ui.font.width(&ask) * 0.5,
            36.,
            66.,
            &ask,
            if queued > 0 { MINT } else { LIGHT },
            ask_bg,
        );
        let x = end - 118.;
        let active = self.settings || self.hover == Some(Action::Settings);
        if active {
            ui.round(x, 19., 40., 34., HOT);
        }
        let icon = if self.held {
            [1., 0.6, 0.22]
        } else if active {
            MINT
        } else {
            MUTED
        };
        for (dy, knob) in [(0., 16.), (9., 24.)] {
            ui.fill(x + 11., 30. + dy, 18., 2., icon);
            ui.fill(x + knob - 2., 28. + dy, 4., 6., icon);
        }
        let play = if self.hover == Some(Action::Play) {
            [0.32, 0.89, 0.75]
        } else {
            MINT
        };
        ui.round(end - 73., 20., 67., 32., play);
        ui.text(
            end - 39. - ui.font.width("Play") * 0.5,
            36.,
            59.,
            "Play",
            DARK,
            play,
        );
        let card = (self.width - 2. * GAP).min(434.);
        if let Some(line) = self.draft {
            ui.card(GAP, 68., card, 66.);
            let tail = ui.font.tail(line, card - 42.);
            ui.text(28., 88., card - 24., &format!("{tail}_"), LIGHT, DARK);
            ui.text(
                28.,
                115.,
                card - 24.,
                &format!("Enter to queue    Esc to cancel    {listeners} listening"),
                MINT,
                DARK,
            );
        }
        if let Some(msg) = self.notice {
            let y = if self.draft.is_some() { 144. } else { 68. };
            ui.message(y, card, msg);
        }
    }
}

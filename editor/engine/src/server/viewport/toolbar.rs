use genos_render::ScreenRect;
use genos_ui::{Rect, WorkspaceFont};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Action {
    Play,
    Ask,
    Cells,
    Settings,
    Find,
    Panel,
}

pub(super) const GAP: f32 = 14.;
pub(super) type Color = [f32; 3];

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Cells {
    Idle,
    Open,
    Marked,
}
// Like the dock theme, overlay RGB is already display encoded. The overlay
// shader writes it directly, without the scene's tone mapping.
const fn rgb(r: f32, g: f32, b: f32) -> Color {
    [r / 255., g / 255., b / 255.]
}
pub(super) const DARK: Color = rgb(22., 32., 41.);
pub(super) const SOFT: Color = rgb(38., 52., 63.);
pub(super) const HOT: Color = rgb(52., 71., 83.);
pub(super) const LINE: Color = rgb(58., 74., 85.);
pub(super) const LIGHT: Color = rgb(242., 249., 250.);
pub(super) const MUTED: Color = rgb(182., 199., 209.);
pub(super) const MINT: Color = rgb(122., 228., 206.);

fn right(width: f32) -> f32 {
    (width - GAP).min(GAP + 430.)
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
    } else if x >= end - 178. {
        Action::Cells
    } else if x >= end - 248. {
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
    pub height: f32,
    pub label: &'a str,
    pub notice: Option<&'a str>,
    pub ask_open: bool,
    pub cells: Cells,
    pub theme: [Color; 8],
    pub queued: usize,
    pub settings: bool,
    pub held: bool,
    pub hover: Option<Action>,
}
impl Toolbar<'_> {
    pub fn paint(&self, ui: &mut Paint<'_>) {
        let [background, surface, hover, line, text, muted, accent, on_accent] = self.theme;
        let end = right(self.width);
        ui.round(GAP - 1., GAP - 1., end - GAP + 2., 47., line);
        ui.round(GAP, GAP, end - GAP, 44., background);
        if end > 248. {
            if self.hover == Some(Action::Find) {
                ui.round(19., 19., 32., 34., hover);
            }
            for i in -6i8..=6 {
                let dx = f32::from(i);
                let dy = (36. - dx * dx).sqrt().round();
                for sign in [-1., 1.] {
                    ui.fill(33. + dx, 33. + sign * dy, 2., 2., accent);
                    ui.fill(33. + sign * dy, 33. + dx, 2., 2., accent);
                }
                if i >= 0 {
                    ui.fill(37. + dx, 37. + dx, 2., 2., accent);
                }
            }
            ui.text(
                54.,
                36.,
                end - 308.,
                if self.hover == Some(Action::Find) {
                    "Find  Ctrl+F"
                } else {
                    self.label
                },
                text,
                background,
            );
        }
        let queued = self.queued;
        let ask = if queued > 0 {
            format!("Ask {queued}")
        } else {
            "Ask".into()
        };
        let ask_bg = if self.hover == Some(Action::Ask) || self.ask_open {
            surface
        } else {
            background
        };
        ui.round(end - 248., 19., 69., 34., ask_bg);
        ui.text(
            end - 213. - ui.font.width(&ask) * 0.5,
            36.,
            66.,
            &ask,
            if queued > 0 { accent } else { text },
            ask_bg,
        );
        self.paint_cells(ui, end, surface, background, text);
        let x = end - 118.;
        let active = self.settings || self.hover == Some(Action::Settings);
        if active {
            ui.round(x, 19., 40., 34., hover);
        }
        let icon = if self.held {
            [1., 0.6, 0.22]
        } else if active {
            accent
        } else {
            muted
        };
        for (dy, knob) in [(0., 16.), (9., 24.)] {
            ui.fill(x + 11., 30. + dy, 18., 2., icon);
            ui.fill(x + knob - 2., 28. + dy, 4., 6., icon);
        }
        let play = if self.hover == Some(Action::Play) {
            text
        } else {
            accent
        };
        ui.round(end - 73., 20., 67., 32., play);
        ui.text(
            end - 39. - ui.font.width("Play") * 0.5,
            36.,
            59.,
            "Play",
            on_accent,
            play,
        );
        let card = (self.width - 2. * GAP).min(434.);
        if let Some(msg) = self.notice {
            // Leave the composer header and recording controls accessible
            // while terrain streams or the host reports an error.
            let y = if self.ask_open {
                (self.height - 110.).max(68.)
            } else {
                68.
            };
            ui.message(y, card, msg);
        }
    }

    fn paint_cells(&self, ui: &mut Paint<'_>, end: f32, surface: Color, background: Color, text: Color) {
        let cells_bg = if self.hover == Some(Action::Cells) || self.cells != Cells::Idle {
            surface
        } else {
            background
        };
        ui.round(end - 176., 19., 54., 34., cells_bg);
        ui.text(
            end - 149. - ui.font.width("Cells") * 0.5,
            36.,
            50.,
            "Cells",
            text,
            cells_bg,
        );
    }
}

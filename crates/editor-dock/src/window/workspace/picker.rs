//! The picker edits display colors. A light's linear intensity can exceed the display range.
use super::super::SceneHandle;
use super::controls::Act;
use super::draw::{rect, Color, Frame, BG, HOT, LINE, MINT, MUTED, SOFT, TEXT};
use super::pins::Action;
use super::Rect;
use crate::widgets::px;

type Rgb = [f32; 3];
const PALETTE: [[u8; 3]; 10] = [
    [255, 255, 255],
    [255, 235, 201],
    [255, 191, 109],
    [255, 127, 70],
    [255, 88, 98],
    [240, 122, 203],
    [167, 128, 255],
    [94, 156, 255],
    [124, 220, 255],
    [115, 242, 187],
];

#[derive(Clone, Copy, Debug)]
pub(super) struct Picker {
    original: Rgb,
    linear: Rgb,
    hue: f32,
    saturation: f32,
    value: f32,
}

#[derive(Clone, Copy, Debug)]
enum Control {
    Field,
    Hue,
    Sample([u8; 3]),
    Reset,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Track {
    start: Picker,
    control: Control,
    area: Rect,
}

pub(super) fn height(available: f32) -> f32 {
    available.clamp(0., 266.).floor()
}

fn encode(c: f32) -> f32 {
    if c <= 0.003_130_8 {
        c * 12.92
    } else if c >= 1. {
        1.
    } else {
        1.055 * c.powf(1. / 2.4) - 0.055
    }
}

fn decode(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn gain([r, g, b]: Rgb) -> f32 {
    1_f32.max(r).max(g).max(b)
}

fn hue_rgb(hue: f32) -> Rgb {
    let sector = hue * 6.;
    [
        (sector - 3.).abs() - 1.,
        2. - (sector - 2.).abs(),
        2. - (sector - 4.).abs(),
    ]
    .map(|c| c.clamp(0., 1.))
}

impl Picker {
    pub(super) fn new(rgb: Rgb) -> Self {
        Self::from_linear(rgb, rgb)
    }

    fn from_linear(linear: Rgb, original: Rgb) -> Self {
        let scale = gain(original);
        let [r, g, b] = linear.map(|c| encode(c.max(0.) / scale));
        let value = r.max(g).max(b);
        let chroma = value - r.min(g).min(b);
        let sector = if chroma == 0. {
            0.
        } else if r >= g && r >= b {
            ((g - b) / chroma).rem_euclid(6.)
        } else if g >= b {
            (b - r) / chroma + 2.
        } else {
            (r - g) / chroma + 4.
        };
        Self {
            original,
            linear,
            hue: sector / 6.,
            saturation: if value == 0. { 0. } else { chroma / value },
            value,
        }
    }

    pub(super) fn rgb(self) -> Rgb {
        self.linear
    }

    pub(super) fn swatch(self) -> Rgb {
        hue_rgb(self.hue).map(|c| self.value * (1. - self.saturation * (1. - c)))
    }

    pub(super) fn hex(self) -> String {
        let [r, g, b] = self.swatch().map(|c| {
            format!("{:.0}", (c * 255.).round())
                .parse::<u8>()
                .unwrap_or(0)
        });
        format!("#{r:02X}{g:02X}{b:02X}")
    }

    pub(super) fn button(self, ui: &mut Frame, r: Rect, label: &str, action: Act, open: bool) {
        let bg = if open || ui.hot(r) { HOT } else { SOFT };
        ui.round(r, 7., bg);
        let x = r.x + r.w - 158.;
        if r.w < 240. {
            ui.text(rect(r.x + 12., r.y, r.w - 74., r.h), label, TEXT, bg);
            chip(
                ui,
                rect(r.x + r.w - 50., r.y + (r.h - 22.) * 0.5, 35., 22.),
                self.swatch(),
            );
            ui.hits.push((r, action));
            return;
        }
        let y = r.y + r.h * 0.5;
        ui.text(rect(r.x + 12., r.y, r.w - 178., r.h), label, TEXT, bg);
        ui.centered(rect(x, r.y, 88., r.h), &self.hex(), TEXT, bg);
        chip(ui, rect(x + 94., y - 11., 35., 22.), self.swatch());
        for i in -4_i16..=4 {
            if open {
                ui.box_at(
                    rect(x + 141. + f32::from(i), y + 2. - f32::from(i.abs()), 2., 2.),
                    MINT,
                );
            } else {
                ui.box_at(
                    rect(x + 143. - f32::from(i.abs()), y + f32::from(i), 2., 2.),
                    MUTED,
                );
            }
        }
        ui.hits.push((r, action));
    }

    pub(super) fn draw(self, ui: &mut Frame, area: Rect, handle: SceneHandle) {
        let hit = |ui: &mut Frame, area, control| {
            let track = Track {
                start: self,
                control,
                area,
            };
            ui.hits
                .push((area, Act::Panel(handle, Action::Pick(track))));
        };
        let x = area.x + 8.;
        let w = area.w - 16.;
        let y = area.y;
        let bottom = y + area.h;
        let close = rect(x + w - 30., y, 30., 30.);
        let reset = rect(close.x - 96., y, 90., 30.);
        let bg = if ui.hot(reset) { HOT } else { SOFT };
        let sample_width = (w - 220.).clamp(24., 40.);
        let label = x + sample_width + 10.;
        chip(ui, rect(x, y + 3., sample_width, 24.), self.swatch());
        ui.text(
            rect(label, y, reset.x - label - 4., 30.),
            &self.hex(),
            TEXT,
            BG,
        );
        ui.round(reset, 7., bg);
        ui.text(rect(reset.x + 10., y, 49., 30.), "Reset", TEXT, bg);
        chip(
            ui,
            rect(reset.x + 59., y + 6., 22., 18.),
            Self::new(self.original).swatch(),
        );
        hit(ui, reset, Control::Reset);
        ui.dismiss(close, Act::DismissMenu);

        let gap = if area.h < 200. { 10. } else { 15. };
        let strip = rect(x, bottom - 44. - gap, w, 14.);
        let field = rect(x, y + 30. + gap, w, strip.y - y - 30. - 2. * gap);
        if field.h > 0. {
            draw_field(ui, field, hue_rgb(self.hue));
            let cx = field.x + self.saturation * (field.w - 1.);
            let cy = field.y + (1. - self.value) * (field.h - 1.);
            marker(ui, cx, cy, self.swatch());
            hit(ui, field, Control::Field);
        }
        draw_hues(ui, strip);
        marker(ui, x + self.hue * (w - 1.), strip.y + 7., hue_rgb(self.hue));
        hit(ui, rect(x, strip.y - 5., w, 24.), Control::Hue);

        let step = (w + 6.) / px(PALETTE.len());
        for (i, sample) in PALETTE.into_iter().enumerate() {
            let left = (px(i) * step).round();
            let right = (px(i + 1) * step).round();
            let r = rect(x + left, bottom - 30., right - left - 6., 25.);
            let color = sample.map(|c| f32::from(c) / 255.);
            if ui.hot(r) {
                ui.round(rect(r.x - 2., r.y - 2., r.w + 4., r.h + 4.), 7., TEXT);
            }
            ui.round(r, 5., Color::Rgb(color));
            hit(ui, r, Control::Sample(sample));
        }
    }
}

impl Track {
    pub(super) fn at(self, x: f32, y: f32) -> Picker {
        let mut picker = self.start;
        let u = ((x - self.area.x) / (self.area.w - 1.).max(1.)).clamp(0., 1.);
        let scale = gain(picker.original);
        match self.control {
            Control::Field => {
                let v = ((y - self.area.y) / (self.area.h - 1.).max(1.)).clamp(0., 1.);
                picker.saturation = u;
                picker.value = 1. - v;
            }
            Control::Hue => {
                picker.hue = u;
                if picker.saturation == 0. || picker.value == 0. {
                    return picker;
                }
            }
            Control::Sample(sample) => {
                let linear = sample.map(|c| decode(f32::from(c) / 255.) * scale);
                return Picker::from_linear(linear, picker.original);
            }
            Control::Reset => return Picker::new(picker.original),
        }
        picker.linear = picker.swatch().map(|c| decode(c) * scale);
        picker
    }
}

fn chip(ui: &mut Frame, r: Rect, color: Rgb) {
    ui.round(rect(r.x - 1., r.y - 1., r.w + 2., r.h + 2.), 6., LINE);
    ui.round(r, 5., Color::Rgb(color));
}

fn marker(ui: &mut Frame, x: f32, y: f32, color: Rgb) {
    for (radius, ink) in [
        (8., Color::Rgb([0.04; 3])),
        (7., Color::Rgb([1.; 3])),
        (5., Color::Rgb(color)),
    ] {
        ui.round(
            rect(x - radius, y - radius, radius * 2., radius * 2.),
            radius,
            ink,
        );
    }
}

// ScreenRect uses one opaque color per quad. Darker rows need fewer saturation steps.
fn draw_field(ui: &mut Frame, field: Rect, hue: Rgb) {
    const ROWS: u16 = 72;
    let y = |i| (field.h * f32::from(i) / f32::from(ROWS)).round();
    for i in 0..ROWS {
        let top = y(i);
        let h = y(i + 1) - top;
        if h <= 0. {
            continue;
        }
        let value = 1. - f32::from(i) / f32::from(ROWS - 1);
        let cols: u16 = if value < 0.25 {
            20
        } else if value < 0.5 {
            40
        } else {
            80
        };
        let inset = (4. - top.min(field.h - top - h)).max(0.);
        let width = field.w - 2. * inset;
        let x = |j| (width * f32::from(j) / f32::from(cols)).round();
        for j in 0..cols {
            let s = f32::from(j) / f32::from(cols - 1);
            let rgb = hue.map(|c| value * (1. - s * (1. - c)));
            let left = x(j);
            ui.box_at(
                rect(field.x + inset + left, field.y + top, x(j + 1) - left, h),
                Color::Rgb(rgb),
            );
        }
    }
}

fn draw_hues(ui: &mut Frame, strip: Rect) {
    const STEPS: u16 = 144;
    let x = |i| (strip.w * f32::from(i) / f32::from(STEPS)).round();
    for i in 0..STEPS {
        let left = x(i);
        let right = x(i + 1);
        let inset = (4. - left.min(strip.w - right)).max(0.);
        let hue = f32::from(i) / f32::from(STEPS - 1);
        ui.box_at(
            rect(
                strip.x + left,
                strip.y + inset,
                right - left,
                strip.h - 2. * inset,
            ),
            Color::Rgb(hue_rgb(hue)),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::super::draw::Font;
    use super::{height, rect, Act, Action, Frame, Picker, SceneHandle};

    fn click(picker: Picker, x: f32, y: f32) -> Result<Picker, String> {
        let handle = SceneHandle::new(7, 1).ok_or("invalid handle")?;
        let font = Font::default();
        let mut ui = Frame::new(&font, [x, y], [[0.; 3]; 8]);
        picker.draw(&mut ui, rect(0., 0., 320., height(266.)), handle);
        let Some((_, Act::Panel(target, Action::Pick(track)))) =
            ui.hits.into_iter().rev().find(|(r, _)| r.contains(x, y))
        else {
            return Err(format!("no color control at {x}, {y}"));
        };
        assert_eq!(target, handle);
        Ok(track.at(x, y))
    }

    #[test]
    fn choosing_a_hue_on_gray_keeps_the_level_until_saturation_changes() -> Result<(), String> {
        for level in [0., 0.215_86, 4.] {
            let gray = Picker::new([level; 3]);
            let blue = click(gray, 210., 214.)?;
            assert_eq!(blue.rgb().map(f32::to_bits), [level.to_bits(); 3]);
            let bright = click(blue, 311., 45.)?;
            assert_eq!(bright.hex(), "#0000FF");
            assert_eq!(
                bright.rgb().map(f32::to_bits),
                [0, 0, level.max(1.).to_bits()]
            );
        }
        Ok(())
    }

    #[test]
    fn samples_use_display_rgb_and_reset_restores_the_exact_scene_light() -> Result<(), String> {
        let original = [2., 0.431_72, 0.];
        let picker = Picker::new(original);
        assert_eq!(picker.hex(), "#FF8000");
        let warm = click(picker, 85., 248.)?;
        assert_eq!(warm.hex(), "#FFBF6D");
        let [r, g, b] = warm.rgb();
        assert!((r - 2.).abs() < 1e-5);
        assert!((g - 1.042).abs() < 0.001);
        assert!((b - 0.306).abs() < 0.001);
        let reset = click(warm, 265., 15.)?;
        assert_eq!(reset.rgb().map(f32::to_bits), original.map(f32::to_bits));
        Ok(())
    }
}

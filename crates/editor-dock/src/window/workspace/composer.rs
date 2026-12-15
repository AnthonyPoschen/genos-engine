use super::audio::{timer, Recording};
use super::controls::Act;
use super::draw::{rect, Color, Frame, DARK, HOT, LINE, MINT, MUTED, SOFT, TEXT};
use super::{Editor, Rect};
use crate::widgets::px;

impl Editor {
    pub(super) fn composer_status(&self) -> bool {
        !matches!(self.workspace.recording, Recording::Idle)
    }

    pub(super) fn draw_composer(&self, ui: &mut Frame, field: Rect, lines: &[&str]) {
        let recording = &self.workspace.recording;
        let active = matches!(recording, Recording::Active(_));
        let attached = matches!(recording, Recording::Ready(_));
        let left = field.x + 16.;
        let bottom = field.y + field.h;
        ui.round(field, 22., SOFT);
        for (i, &line) in lines.iter().enumerate() {
            let area = rect(left, field.y + px(i) * 22., field.w - 108., 50.);
            if line.is_empty() {
                ui.text(area, "What should change?", MUTED, SOFT);
            } else {
                ui.text(area, line, TEXT, SOFT);
            }
        }
        let caret = ui.font.width(lines.last().copied().unwrap_or(""));
        ui.box_at(
            rect(
                left - 1. + caret,
                field.y + 15. + px(lines.len() - 1) * 22.,
                1.,
                20.,
            ),
            MINT,
        );

        let right = rect(field.x + field.w - 43., bottom - 43., 36., 36.);
        let mic = rect(right.x - 40., right.y, 36., 36.);
        if active || attached {
            ui.dismiss(mic, Act::RemoveRecording);
        } else {
            let bg = if ui.hot(mic) { HOT } else { SOFT };
            ui.round(mic, 18., bg);
            microphone(ui, mic.x + 18., mic.y + 18., TEXT, bg);
            ui.hits.push((mic, Act::Record));
        }
        let status = rect(left + 19., bottom - 39., field.w - 135., 28.);
        match recording {
            Recording::Idle => (),
            Recording::Error(message) => {
                ui.text(
                    rect(left, status.y, field.w - 108., 28.),
                    message,
                    MUTED,
                    SOFT,
                );
            }
            Recording::Active(capture) => {
                ui.round(
                    rect(left + 1., bottom - 30., 10., 10.),
                    5.,
                    Color::Rgb([1., 0.42, 0.4]),
                );
                ui.text(status, &timer(capture.duration_ms()), TEXT, SOFT);
                ui.round(right, 18., MINT);
                ui.round(rect(right.x + 12., right.y + 12., 12., 12.), 3., DARK);
                ui.hits.push((right, Act::StopRecording));
                return;
            }
            Recording::Ready(clip) => {
                microphone(ui, left + 6., bottom - 25., MINT, SOFT);
                ui.text(status, &timer(clip.duration_ms()), TEXT, SOFT);
            }
        }
        let enabled = attached || !self.workspace.draft.trim().is_empty();
        let (bg, ink) = if enabled {
            (if ui.hot(right) { TEXT } else { MINT }, DARK)
        } else {
            (LINE, MUTED)
        };
        ui.round(right, 18., bg);
        let x = right.x + 18.;
        let y = right.y + 18.;
        ui.box_at(rect(x - 1., y - 7., 2., 15.), ink);
        for d in 0_i16..=6 {
            let offset = f32::from(d);
            for dx in [offset, -offset] {
                ui.box_at(rect(x - 1. + dx, y - 8. + offset, 2., 2.), ink);
            }
        }
        if enabled {
            ui.hits.push((right, Act::Send));
        }
    }
}

fn microphone(ui: &mut Frame, x: f32, y: f32, ink: Color, bg: Color) {
    ui.round(rect(x - 8., y - 8., 16., 16.), 8., ink);
    ui.round(rect(x - 6., y - 6., 12., 12.), 6., bg);
    ui.box_at(rect(x - 8., y - 8., 16., 7.), bg);
    ui.round(rect(x - 4., y - 10., 8., 14.), 4., ink);
    ui.round(rect(x - 2., y - 8., 4., 10.), 2., bg);
    ui.box_at(rect(x - 1., y + 7., 2., 4.), ink);
    ui.box_at(rect(x - 4., y + 10., 8., 2.), ink);
}

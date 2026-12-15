use super::audio::{timer, Recording};
use super::controls::Act;
use super::draw::{rect, Color, Frame, BG, DARK, HOT, LINE, MINT, MUTED, SOFT, TEXT};
use super::{Editor, Rect};
use crate::widgets::px;

pub(super) fn mic_button(field: Rect) -> Rect {
    rect(field.x + field.w - 83., field.y + field.h - 43., 36., 36.)
}

impl Editor {
    pub(super) fn walkthrough_controls(&self, ui: &mut Frame, x: f32, y: f32) {
        let (label, active) = match &self.workspace.recording {
            Recording::Active(capture) => (timer(capture.duration_ms()), true),
            Recording::Ready(clip) => (timer(clip.duration_ms()), false),
            Recording::Error(_) | Recording::Idle => (String::from("Mic off"), false),
        };
        if active {
            ui.round(
                rect(x + 5., y + 12., 10., 10.),
                5.,
                Color::Rgb([1., 0.42, 0.4]),
            );
            stop_button(ui, rect(x + 98., y + 1., 32., 32.));
        } else {
            microphone(ui, x + 10., y + 16., MUTED, BG);
        }
        ui.text(rect(x + 21., y, 46., 34.), &label, TEXT, BG);
        ui.dismiss(rect(x + 64., y + 1., 32., 32.), Act::RemoveRecording);
    }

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
        let mic = mic_button(field);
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
                stop_button(ui, right);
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

fn stop_button(ui: &mut Frame, button: Rect) {
    let radius = button.w / 2.;
    ui.round(button, radius, if ui.hot(button) { TEXT } else { MINT });
    ui.round(
        rect(button.x + radius - 6., button.y + radius - 6., 12., 12.),
        3.,
        DARK,
    );
    ui.hits.push((button, Act::StopRecording));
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

use super::controls::Act;
use super::draw::{rect, Frame, BG, DARK, HOT, MINT, MUTED, SOFT, TEXT};
use super::paint::{GAP, TOP};
use crate::widgets::px;
use genos_json::{array, bool as flag, object, string, Value};

/// Project choices for Play. The panel numbers the labels from 1.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayMenu {
    pub title: String,
    pub status: String,
    pub choices: Vec<String>,
    /// Disabled choices stay visible and ignore clicks.
    pub enabled: bool,
}

impl PlayMenu {
    pub(super) fn json(&self) -> Value {
        object([
            ("title", string(&self.title)),
            ("status", string(&self.status)),
            ("choices", array(self.choices.iter().map(string).collect())),
            ("enabled", flag(self.enabled)),
        ])
    }

    pub(super) fn draw(&self, ui: &mut Frame, viewport_width: f32) {
        const STEP: f32 = 46.;
        let width = (viewport_width - 2. * GAP).clamp(1., 336.);
        let left = viewport_width - width - GAP;
        let x = left + GAP;
        let inner = width - 2. * GAP;
        let status = ui.font.lines(&self.status, inner);
        let header = 46. + 22. * px(status.len());
        let rows = if self.choices.is_empty() {
            0.
        } else {
            STEP * px(self.choices.len()) + 6.
        };
        ui.panel(rect(left, TOP, width, header + rows));
        ui.text(rect(x, TOP + 10., inner, 24.), &self.title, MINT, BG);
        for (i, line) in status.iter().enumerate() {
            ui.text(rect(x, TOP + 34. + px(i) * 22., inner, 22.), line, TEXT, BG);
        }
        for (i, label) in self.choices.iter().enumerate() {
            let y = TOP + header + STEP * px(i);
            let row = rect(x, y, inner, 40.);
            let hot = self.enabled && ui.hot(row);
            let bg = if hot { HOT } else { SOFT };
            let text = if self.enabled { TEXT } else { MUTED };
            ui.round(row, 7., bg);
            let key = rect(x + 8., y + 8., 24., 24.);
            let key_bg = if self.enabled { MINT } else { BG };
            ui.round(key, 5., key_bg);
            ui.centered(
                key,
                &(i + 1).to_string(),
                if self.enabled { DARK } else { MUTED },
                key_bg,
            );
            ui.text(rect(x + 42., y, inner - 52., row.h), label, text, bg);
            if self.enabled {
                ui.hits.push((row, Act::PlayChoice(i)));
            }
        }
    }
}

impl PlayMenu {
    /// Draw only the project's controls. Return the choice under the pointer.
    #[must_use]
    pub fn game_overlay(
        menu: Option<&Self>,
        hint: &str,
        [width, height]: [f32; 2],
        pointer: [f32; 2],
    ) -> (Vec<genos_ui::Paint>, Option<usize>) {
        use super::super::custom::{Custom, Theme};
        use super::draw::Font;
        static THEME: std::sync::OnceLock<Theme> = std::sync::OnceLock::new();
        let theme = THEME.get_or_init(|| Custom::default().layout.theme);
        let font = Font::default();
        let mut ui = Frame::new(&font, pointer, *theme);
        if let Some(menu) = menu {
            menu.draw(&mut ui, width);
        }
        if !hint.is_empty() {
            let inner = (width - 4. * GAP).max(1.);
            let lines = font.lines(hint, inner);
            let h = 22. * px(lines.len()) + 12.;
            let y = height - GAP - h;
            ui.panel(rect(GAP, y, inner + 2. * GAP, h));
            for (i, line) in lines.iter().enumerate() {
                ui.text(
                    rect(2. * GAP, y + 6. + px(i) * 22., inner, 22.),
                    line,
                    TEXT,
                    BG,
                );
            }
        }
        let choice = ui.hits.iter().find_map(|(row, action)| {
            let Act::PlayChoice(index) = action else {
                return None;
            };
            ui.hot(*row).then_some(*index)
        });
        (ui.paints, choice)
    }
}

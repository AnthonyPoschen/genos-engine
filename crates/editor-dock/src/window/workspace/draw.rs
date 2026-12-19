use super::{controls::Act, Editor};
use crate::widgets::{fill, px};
use genos_ui::{OutlineFont, Paint, Rect};

use super::super::custom::Theme;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Color {
    Theme(usize),
    Rgb([f32; 3]),
}
pub(super) const BG: Color = Color::Theme(0);
pub(super) const SOFT: Color = Color::Theme(1);
pub(super) const HOT: Color = Color::Theme(2);
pub(super) const LINE: Color = Color::Theme(3);
pub(super) const TEXT: Color = Color::Theme(4);
pub(super) const MUTED: Color = Color::Theme(5);
pub(super) const MINT: Color = Color::Theme(6);
pub(super) const DARK: Color = Color::Theme(7);

pub(super) fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect {
        x: x.round(),
        y: y.round(),
        w: w.round(),
        h: h.round(),
    }
}
fn mix(bg: [f32; 3], fg: [f32; 3], t: f32) -> [f32; 3] {
    std::array::from_fn(|i| bg[i] + (fg[i] - bg[i]) * t)
}

pub(super) use genos_ui::WorkspaceFont as Font;

impl Editor {
    pub fn set_workspace_font(&mut self, face: &OutlineFont) {
        self.workspace.font = Font::new(face);
    }
}

pub(super) struct Frame<'a> {
    pub paints: Vec<Paint>,
    pub hits: Vec<(Rect, Act)>,
    pub object_card: Option<Rect>,
    pub parent: Option<(Rect, std::ops::Range<usize>)>,
    pub submenu: Option<super::submenu::Layout>,
    pub inspector_rows: Vec<(Option<super::super::SceneHandle>, String, [f32; 2])>,
    pub settings: Vec<crate::DebugWidget>,
    pub font: &'a Font,
    pointer: [f32; 2],
    theme: Theme,
    overflow: Option<(Rect, String)>,
}

impl<'a> Frame<'a> {
    pub fn new(font: &'a Font, pointer: [f32; 2], theme: Theme) -> Self {
        Self {
            paints: vec![],
            hits: vec![],
            object_card: None,
            parent: None,
            submenu: None,
            inspector_rows: Vec::new(),
            settings: vec![],
            font,
            pointer,
            theme,
            overflow: None,
        }
    }

    fn rgb(&self, color: Color) -> [f32; 3] {
        match color {
            Color::Theme(index) => self.theme[index],
            Color::Rgb(rgb) => rgb,
        }
    }

    pub fn box_at(&mut self, r: Rect, color: Color) {
        let rgb = self.rgb(color);
        fill(&mut self.paints, r, rgb);
    }

    pub fn round(&mut self, r: Rect, radius: f32, color: Color) {
        let radius = radius.min(r.w / 2.0).min(r.h / 2.0).floor();
        self.box_at(rect(r.x, r.y + radius, r.w, r.h - 2.0 * radius), color);
        let mut i = 0.0;
        while i < radius {
            let dy = radius - i - 0.5;
            let inset = (radius - (radius * radius - dy * dy).sqrt()).round();
            for y in [r.y + i, r.y + r.h - i - 1.0] {
                self.box_at(rect(r.x + inset, y, r.w - 2.0 * inset, 1.0), color);
            }
            i += 1.0;
        }
    }

    pub fn panel(&mut self, r: Rect) {
        let start = self.paints.len();
        self.round(
            rect(r.x - 1.0, r.y - 1.0, r.w + 2.0, r.h + 3.0),
            12.0,
            Color::Rgb([0.045, 0.078, 0.097]),
        );
        self.round(r, 11.0, BG);
        self.parent = Some((r, start..self.paints.len()));
        self.hits.push((r, Act::Block));
    }

    pub fn text(&mut self, r: Rect, label: &str, fg: Color, bg: Color) {
        let (fg, bg) = (self.rgb(fg), self.rgb(bg));
        if self.font.width(label) > r.w && self.hot(r) {
            self.overflow = Some((r, label.to_string()));
        }
        self.font.paint(r, label, fg, bg, |p| self.paints.push(p));
    }

    /// Reveal a long path or description without resizing its source row.
    pub fn show_overflow(&mut self, [w, h]: [f32; 2]) {
        let Some((row, label)) = self.overflow.take() else {
            return;
        };
        let width = (self.font.width(&label) + 28.0).min(490.0).min(w - 28.0);
        let lines = self.font.lines(&label, width - 26.0);
        let below = h - row.y - row.h;
        let space = below.max(row.y);
        let visible = (1..=lines.len())
            .take_while(|visible| px(*visible) * 22.0 + 28.0 <= space)
            .count();
        if visible == 0 {
            return;
        }
        let height = px(visible) * 22.0 + 16.0;
        let x = row.x.min(w - width - 14.0).max(14.0);
        let y = if below >= height + 10.0 {
            row.y + row.h + 6.0
        } else {
            row.y - height - 6.0
        };
        self.panel(rect(x, y, width, height));
        for (i, line) in lines.into_iter().take(visible).enumerate() {
            self.text(
                rect(x + 13.0, y + 8.0 + px(i) * 22.0, width - 24.0, 22.0),
                line,
                TEXT,
                BG,
            );
        }
    }

    pub fn centered(&mut self, r: Rect, label: &str, fg: Color, bg: Color) {
        let d = ((r.w - self.font.width(label)) / 2.0).max(0.0).floor();
        self.text(rect(r.x + d, r.y, r.w - d, r.h), label, fg, bg);
    }

    pub fn hot(&self, r: Rect) -> bool {
        r.contains(self.pointer[0], self.pointer[1])
    }

    pub fn button(&mut self, r: Rect, label: &str, action: Act, color: Color) {
        let active = color == MINT;
        let bg = if self.hot(r) {
            if active {
                Color::Rgb(mix(self.rgb(MINT), self.rgb(TEXT), 0.25))
            } else {
                HOT
            }
        } else {
            color
        };
        self.round(r, 7.0, bg);
        self.centered(
            rect(r.x + 5.0, r.y, r.w - 10.0, r.h),
            label,
            if active { DARK } else { TEXT },
            bg,
        );
        self.hits.push((r, action));
    }

    pub fn back(&mut self, card: Rect, action: Act) {
        let r = rect(card.x + 8., card.y + 8., 32., 32.);
        if self.hot(r) {
            self.round(r, 7., HOT);
        }
        for i in -6_i16..=6 {
            self.box_at(rect(r.x + 10. + f32::from(i.abs()), r.y + 15. + f32::from(i), 2., 2.), TEXT);
        }
        self.box_at(rect(r.x + 11., r.y + 15., 12., 2.), TEXT);
        self.hits.push((r, action));
    }

    pub fn close(&mut self, r: Rect) {
        self.dismiss(r, Act::Close);
    }

    pub fn dismiss(&mut self, r: Rect, action: Act) {
        if self.hot(r) {
            self.round(r, 7.0, HOT);
        }
        let x = r.x + r.w / 2.0;
        let y = r.y + r.h / 2.0;
        for i in -5_i16..=5 {
            for dx in [i, -i] {
                self.box_at(
                    rect(x + f32::from(dx) - 1.0, y + f32::from(i), 2.0, 1.0),
                    MUTED,
                );
            }
        }
        self.hits.push((r, action));
    }

    pub fn search_icon(&mut self, x: f32, y: f32, color: Color, bg: Color) {
        self.round(rect(x, y, 14.0, 14.0), 7.0, color);
        self.round(rect(x + 2.0, y + 2.0, 10.0, 10.0), 5.0, bg);
        for d in [11.0, 12.0, 13.0, 14.0, 15.0] {
            self.box_at(rect(x + d, y + d, 2.0, 2.0), color);
        }
    }

    pub fn mark(&mut self, x: f32, y: f32, size: f32) {
        for sx in [-1.0, 1.0] {
            for sy in [-1.0, 1.0] {
                let x = x + sx * size;
                let y = y + sy * size;
                for (w, h) in [(12.0, 2.0), (2.0, 12.0)] {
                    let left = if sx > 0.0 { x - w } else { x };
                    let top = if sy > 0.0 { y - h } else { y };
                    self.box_at(rect(left - 1.0, top - 1.0, w + 2.0, h + 2.0), BG);
                    self.box_at(rect(left, top, w, h), TEXT);
                }
            }
        }
    }
}

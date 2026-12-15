use super::super::{tools::Preview, EditorPaint, SceneHandle, Vec3};
use super::controls::{Act, Track};
use super::draw::{rect, Frame, BG, HOT, LINE, MINT, MUTED, SOFT, TEXT};
use super::{view_rect, Editor, Rect, Surface, Target};
use crate::widgets::px;

const GAP: f32 = 14.0;
const TOP: f32 = 68.0;
const ROW: f32 = 46.0;

fn capacity(height: f32, step: f32, max: usize) -> usize {
    (1..=max).take_while(|n| px(*n) * step <= height).count().max(1)
}

impl Editor {
    pub(in crate::window) fn paint_workspace(&mut self) -> EditorPaint {
        let viewport = view_rect(self.viewport);
        let mut strokes = self.pulse_strokes(viewport);
        if self.workspace.gizmos() {
            strokes.extend(self.live.gizmos.overlay().strokes);
        }
        let mut frame = self.workspace_frame();
        frame.show_overflow(self.viewport);
        let Frame {
            paints: mut rects,
            hits,
            ..
        } = frame;
        let covers: Vec<_> = hits
            .into_iter()
            .filter_map(|(r, act)| matches!(act, Act::Block).then_some(r))
            .collect();
        strokes.extend(self.indicator_strokes(viewport, &covers));
        // The renderer draws lines last. Keep world annotations under floating panels.
        for r in covers {
            strokes.retain(|s| {
                s.a[0].max(s.b[0]) + s.width < r.x
                    || s.a[0].min(s.b[0]) - s.width > r.x + r.w
                    || s.a[1].max(s.b[1]) + s.width < r.y
                    || s.a[1].min(s.b[1]) - s.width > r.y + r.h
            });
        }
        if let Some(area) = self.settings_area() {
            let mut over = Vec::new();
            self.panel.paint(area, self.viewport, &mut rects, &mut over);
            rects.extend(over);
        }
        EditorPaint {
            rects,
            strokes,
            viewport,
        }
    }

    pub(super) fn anchor(&self, h: SceneHandle) -> Option<[f32; 2]> {
        if let Some(pixel) = self.icon_pixel(h) {
            return Some(pixel);
        }
        let point = self.scene.models().find(|(id, _)| *id == h).map_or_else(
            || self.scene.world_matrix(h).transform_point(self.pivot_offset(h)),
            |(_, m)| Vec3::new(m.center[0], m.center[1], m.center[2]),
        );
        self.project(point)
            .filter(|[x, y]| view_rect(self.viewport).contains(*x, *y))
    }

    pub(super) fn workspace_frame(&self) -> Frame<'_> {
        let mut ui = Frame::new(&self.workspace.font, self.live.last, self.custom.layout.theme);
        let panel = self.workspace.surface;
        let subject = if panel == Surface::Find {
            self.finder
                .hits
                .get(self.finder.cursor)
                .and_then(|hit| match hit.target {
                    Target::Object(h) => Some(h),
                    Target::Asset(_) => None,
                })
        } else {
            self.selection
        };
        let at = subject.and_then(|h| self.anchor(h));
        if let Some([x, y]) = at.filter(|_| !self.workspace.gizmos()) {
            ui.mark(x, y, 25.0);
        }
        if let Some(preview) = self.tool_preview() {
            self.draw_preview(&mut ui, &preview);
        } else {
            if panel == Surface::Scene {
                self.draw_components(&mut ui);
            }
            self.draw_bar(&mut ui);
            match panel {
                Surface::Scene if self.selection.is_some() || self.assets.selected_path().is_some() => {
                    self.draw_selection(&mut ui, at);
                }
                Surface::Find => self.draw_find(&mut ui),
                Surface::Inspect => self.draw_inspect(&mut ui, at),
                Surface::Ask => self.draw_ask(&mut ui, at),
                Surface::Move => self.draw_move(&mut ui),
                Surface::Settings => self.draw_settings(&mut ui),
                Surface::Scene | Surface::Dock => (),
            }
        }
        self.draw_note(&mut ui);
        ui
    }

    fn draw_bar(&self, ui: &mut Frame) {
        let width = self.panel_width("toolbar");
        let compact = width < 365.0;
        let pending = self.workspace.requests.len();
        let ask = if pending == 0 {
            "Ask".to_owned()
        } else {
            format!("Ask  {pending}")
        };
        let name = self.scene_label();
        let find_w = if compact { 75.0 } else { 124.0 };
        let ask_w = if pending == 0 { 54.0 } else { 77.0 };
        let name_w = (ui.font.width(name) + 51.0)
            .min(width - find_w - ask_w - 54.0)
            .max(38.0);
        let bar = self.place_panel("toolbar", rect(GAP, GAP, name_w + find_w + ask_w + 54.0, 44.0));
        let x = bar.x + name_w;
        let y = bar.y + 5.0;
        ui.panel(bar);
        let logo = bar.x + 13.0;
        for (i, w) in [(0., 16.), (5., 10.), (10., 16.)] {
            ui.box_at(rect(logo, y + 11.0 + i, w, 2.0), MINT);
        }
        ui.box_at(rect(logo, y + 12.0, 2.0, 10.0), MINT);
        ui.box_at(rect(logo + 14.0, y + 16.0, 2.0, 6.0), MINT);
        ui.text(rect(bar.x + 39.0, y, name_w - 44.0, 34.0), name, TEXT, BG);
        ui.box_at(rect(x - 2.0, y + 7.0, 1.0, 20.0), LINE);
        let find = rect(x + 2.0, y, find_w - 4.0, 34.0);
        let bg = if ui.hot(find) || self.workspace.surface == Surface::Find {
            SOFT
        } else {
            BG
        };
        ui.round(find, 7.0, bg);
        ui.search_icon(x + 12.0, y + 9.0, TEXT, bg);
        ui.text(rect(x + 35.0, y, 38.0, 34.0), "Find", TEXT, bg);
        if !compact {
            ui.text(rect(x + 76.0, y, 46.0, 34.0), "Ctrl K", MUTED, bg);
        }
        ui.hits.push((find, Act::Show("find")));
        let x = x + find_w;
        ui.button(
            rect(x, y, ask_w, 34.0),
            &ask,
            Act::Show("ask"),
            if pending == 0 { BG } else { MINT },
        );
        let x = x + ask_w + 5.0;
        let settings = rect(x, y, 40.0, 34.0);
        if ui.hot(settings) || self.workspace.surface == Surface::Settings {
            ui.round(settings, 7.0, SOFT);
        }
        for (offset, knob) in [(12.0, 16.0), (21.0, 24.0)] {
            ui.box_at(rect(x + 11.0, y + offset, 18.0, 2.0), MUTED);
            ui.round(rect(x + knob - 2.0, y + offset - 2.0, 4.0, 6.0), 1.0, TEXT);
        }
        ui.hits.push((settings, Act::Show("settings")));
        if self.hold {
            ui.button(
                rect(self.viewport[0] - 111.0, GAP, 97.0, 36.0),
                "Resume",
                Act::Command("hold"),
                MINT,
            );
        }
    }

    fn panel_width(&self, name: &str) -> f32 {
        let max = (self.viewport[0] - GAP * 2.0).max(1.);
        self.custom.layout.panels.get(name).and_then(|p| p.width).unwrap_or(max).min(max)
    }

    fn place_panel(&self, name:&str, mut area: Rect) -> Rect {
        if let Some(panel) = self.custom.layout.panels.get(name) {
            area.x = panel.x.unwrap_or(area.x).min(self.viewport[0]-area.w-4.).max(0.);
            area.y = panel.y.unwrap_or(area.y).min(self.viewport[1]-area.h-4.).max(0.);
        }
        area
    }

    fn card(&self, name: &str, height: f32, at: Option<[f32; 2]>, attached: bool) -> Rect {
        let [w, h] = self.viewport;
        let width = self.panel_width(name);
        let [x, y] = at.unwrap_or([0.0, h / 2.0]);
        let right = w - width - GAP;
        let left = if x < w / 2.0 {
            if attached {
                x + 57.0
            } else {
                right
            }
        } else if attached {
            x - width - 57.0
        } else {
            GAP
        };
        let top = if attached {
            y - height * 0.5
        } else {
            (h - height) * 0.5
        };
        let min_y = if self.tools.active() { GAP } else { TOP };
        self.place_panel(name, rect(
            left.min(right).max(GAP),
            top.max(min_y).min(h - height - GAP).max(4.0),
            width,
            height,
        ))
    }

    fn draw_selection(&self, ui: &mut Frame, at: Option<[f32; 2]>) {
        let tools = self.selection_tools();
        let limit = tools.len().min(self.tool_capacity());
        let offset = self.workspace.scroll.min(tools.len() - limit);
        let r = self.card("selection", 98.0 + px(limit) * 37.0, at, true);
        if let Some([x, y]) = at {
            let (a, b) = if r.x > x {
                (x + 25.0, r.x)
            } else {
                (r.x + r.w, x - 25.0)
            };
            if b > a && y >= r.y && y < r.y + r.h {
                ui.box_at(rect(a, y, b - a, 1.0), TEXT);
                ui.round(
                    rect(if r.x > x { a - 2.0 } else { b - 2.0 }, y - 2.0, 5.0, 5.0),
                    2.0,
                    MINT,
                );
            }
        }
        ui.panel(r);
        ui.round(rect(r.x + 12.0, r.y + 10.0, 34.0, 34.0), 8.0, SOFT);
        let kind = self.kind_of(self.selection).unwrap_or("asset");
        let key = match kind {
            "light" => "L",
            "wall" => "W",
            "solid" => "S",
            "model" => "M",
            "floor" => "F",
            _ => "A",
        };
        ui.centered(rect(r.x + 12.0, r.y + 10.0, 34.0, 34.0), key, MINT, SOFT);
        ui.text(
            rect(r.x + 57.0, r.y + 6.0, r.w - 100.0, 21.0),
            &self.target_name(),
            TEXT,
            BG,
        );
        let detail = if tools.len() > limit {
            format!("{kind}   /   {} tools", tools.len())
        } else {
            format!("{kind}   /   {}", self.scene_label())
        };
        ui.text(
            rect(r.x + 57.0, r.y + 26.0, r.w - 100.0, 19.0),
            &detail,
            MUTED,
            BG,
        );
        ui.close(rect(r.x + r.w - 38.0, r.y + 9.0, 30.0, 30.0));
        let w = (r.w - 32.0) / 3.0;
        let y = r.y + 53.0;
        ui.button(
            rect(r.x + 10.0, y, w, 34.0),
            "Inspect",
            Act::Show("inspect"),
            SOFT,
        );
        if self.selection.is_some() {
            ui.button(
                rect(r.x + w + 16.0, y, w, 34.0),
                "Move",
                Act::Gizmo("translate"),
                SOFT,
            );
        } else {
            ui.button(rect(r.x + w + 16.0, y, w, 34.0), "Find", Act::Show("find"), SOFT);
        }
        ui.button(
            rect(r.x + 2.0 * w + 22.0, y, w, 34.0),
            "Ask",
            Act::Show("ask"),
            MINT,
        );
        for (i, tool) in tools.iter().skip(offset).take(limit).enumerate() {
            ui.button(
                rect(r.x + 10.0, y + 40.0 + px(i) * 37.0, r.w - 20.0, 32.0),
                tool.label(),
                Act::Start(tool.clone()),
                SOFT,
            );
        }
    }

    fn draw_move(&self, ui: &mut Frame) {
        let [w, h] = self.viewport;
        let width = self.panel_width("move");
        let area = self.place_panel("move", rect((w-width)*0.5, h-64.0, width, 48.0));
        let (x, y) = (area.x, area.y);
        ui.panel(area);
        let step = (width - 10.0) / 5.0;
        for (i, (name, mode)) in [("Move", "translate"), ("Rotate", "rotate"), ("Scale", "scale")]
            .into_iter()
            .enumerate()
        {
            let color = if self.gizmo_mode() == mode { MINT } else { SOFT };
            ui.button(
                rect(x + 7.0 + px(i) * step, y + 7.0, step - 4.0, 34.0),
                name,
                Act::Gizmo(mode),
                color,
            );
        }
        ui.button(
            rect(x + 7.0 + 3.0 * step, y + 7.0, step - 4.0, 34.0),
            "Undo",
            Act::Command("undo"),
            BG,
        );
        ui.button(
            rect(x + 7.0 + 4.0 * step, y + 7.0, step - 4.0, 34.0),
            "Done",
            Act::Close,
            SOFT,
        );
    }

    pub(super) fn page_size(&self) -> usize {
        capacity(self.viewport[1] - TOP - 170.0, ROW, 8)
    }

    pub(super) fn result_range(&self) -> (usize, usize) {
        let size = self.page_size();
        let count = self.finder.hits.len();
        let first = (self.finder.cursor / size * size).min(count);
        (first, (first + size).min(count))
    }

    fn draw_find(&self, ui: &mut Frame) {
        let finder = &self.finder;
        let (start, end) = self.result_range();
        let count = finder.hits.len();
        let width = self.panel_width("find");
        let height = 150.0 + px((end - start).max(1)) * ROW;
        let area = self.place_panel("find", rect(GAP, TOP, width, height));
        let (x,y) = (area.x,area.y);
        ui.panel(area);
        ui.search_icon(x + 16.0, y + 15.0, MUTED, BG);
        let text = if finder.query.is_empty() {
            if finder.assets {
                "Search project assets"
            } else {
                "Search scene objects"
            }
        } else {
            ui.font.tail(&finder.query, width - 155.0)
        };
        let color = if finder.query.is_empty() { MUTED } else { TEXT };
        ui.text(rect(x + 42.0, y + 6.0, width - 110.0, 34.0), text, color, BG);
        let caret = if finder.query.is_empty() {
            0.0
        } else {
            ui.font.width(text)
        };
        ui.box_at(rect(x + 41.0 + caret, y + 14.0, 1.0, 19.0), MINT);
        if !finder.query.is_empty() {
            ui.button(
                rect(x + width - 103.0, y + 8.0, 58.0, 30.0),
                "Clear",
                Act::Clear,
                BG,
            );
        }
        ui.close(rect(x + width - 39.0, y + 8.0, 30.0, 30.0));
        self.draw_filters(ui, x, y, width);
        self.draw_matches(ui, x, y, width);
        let foot = y + height - 35.0;
        let range = if count == 0 {
            "0 results".into()
        } else {
            format!("{} - {end} of {count}", start + 1)
        };
        ui.text(rect(x + 18.0, foot, width - 164.0, 28.0), &range, MUTED, BG);
        if start > 0 {
            ui.button(
                rect(x + width - 147.0, foot, 64.0, 28.0),
                "Prev",
                Act::Page(false),
                SOFT,
            );
        }
        if end < count {
            ui.button(
                rect(x + width - 76.0, foot, 64.0, 28.0),
                "Next",
                Act::Page(true),
                SOFT,
            );
        }
    }

    fn draw_filters(&self, ui: &mut Frame, x:f32, y:f32, width: f32) {
        let finder = &self.finder;
        let step = (width - 24.0) * 0.5;
        for (n, name) in [(false, "Scene"), (true, "Assets")] {
            ui.button(
                rect(x + 10.0 + if n { step + 4.0 } else { 0.0 }, y + 47.0, step, 31.0),
                name,
                Act::Scope(n),
                if finder.assets == n { MINT } else { SOFT },
            );
        }
        if finder.assets {
            ui.text(
                rect(x + 15.0, y + 82.0, width - 120.0, 27.0),
                "Project library",
                MUTED,
                BG,
            );
            ui.button(
                rect(x + width - 98.0, y + 81.0, 87.0, 28.0),
                "Refresh",
                Act::Refresh,
                BG,
            );
        } else {
            let radius = finder
                .radius
                .map_or_else(|| "Any distance".into(), |m| format!("Within {m} m"));
            ui.button(
                rect(x + 10.0, y + 81.0, step, 28.0),
                if finder.nearest {
                    "Nearest first"
                } else {
                    "Best match"
                },
                Act::Sort,
                BG,
            );
            ui.button(
                rect(x + 14.0 + step, y + 81.0, step, 28.0),
                &radius,
                Act::Range,
                BG,
            );
        }
    }

    fn draw_matches(&self, ui: &mut Frame, x:f32, y:f32, width: f32) {
        let finder = &self.finder;
        let (start, end) = self.result_range();
        let count = finder.hits.len();
        let top = y + 111.0;
        if count == 0 {
            ui.centered(rect(x + 10.0, top, width - 20.0, ROW), "No matches", MUTED, BG);
        }
        for (i, hit) in finder.hits[start..end].iter().enumerate() {
            let band = rect(x + 9.0, top + px(i) * ROW, width - 18.0, ROW - 2.0);
            let bg = if ui.hot(band) {
                HOT
            } else if i + start == finder.cursor {
                SOFT
            } else {
                BG
            };
            ui.round(band, 6.0, bg);
            let right = if let Some(d) = hit.distance {
                ui.centered(
                    rect(x + width - 104.0, band.y, 94.0, 23.0),
                    &format!("{d:.1} m"),
                    MINT,
                    bg,
                );
                116.0
            } else {
                35.0
            };
            ui.text(
                rect(x + 19.0, band.y + 1.0, width - right, 22.0),
                &hit.label,
                TEXT,
                bg,
            );
            ui.text(
                rect(x + 19.0, band.y + 22.0, width - 38.0, 20.0),
                &hit.detail,
                MUTED,
                bg,
            );
            ui.hits.push((band, Act::Choose(start + i)));
        }
    }

    fn tool_capacity(&self) -> usize {
        capacity(self.viewport[1] - TOP - 120.0, 37.0, 8)
    }
    fn bill_capacity_visible(&self) -> usize {
        capacity(self.viewport[1] - TOP - 126.0, 32.0, 12)
    }
    fn request_capacity(&self) -> usize {
        capacity(self.viewport[1] - TOP - 276.0, 35.0, 4)
    }

    pub(super) fn scroll_limit(&self) -> usize {
        match self.workspace.surface {
            Surface::Scene => self.selection_tools().len().saturating_sub(self.tool_capacity()),
            Surface::Inspect => self.bill().len().saturating_sub(self.bill_capacity_visible()),
            Surface::Ask => self
                .workspace
                .requests
                .len()
                .saturating_sub(self.request_capacity()),
            Surface::Move | Surface::Find | Surface::Settings | Surface::Dock => 0,
        }
    }

    fn draw_inspect(&self, ui: &mut Frame, at: Option<[f32; 2]>) {
        let bill = self.bill();
        let total = bill.len();
        let n = total.min(self.bill_capacity_visible());
        let start = self.workspace.scroll.min(total - n);
        let r = self.card("inspect", 101.0 + px(n) * 32.0, at, false);
        ui.panel(r);
        ui.text(
            rect(r.x + 17.0, r.y + 8.0, r.w - 58.0, 32.0),
            &self.target_name(),
            TEXT,
            BG,
        );
        ui.close(rect(r.x + r.w - 41.0, r.y + 8.0, 32.0, 32.0));
        for (i, line) in bill.iter().skip(start).take(n).enumerate() {
            let b = rect(r.x + 10.0, r.y + 46.0 + px(i) * 32.0, r.w - 20.0, 31.0);
            let enabled = line.opens.is_some() || line.act.is_some();
            let bg = if enabled && ui.hot(b) {
                HOT
            } else if enabled {
                SOFT
            } else {
                BG
            };
            let fg = if enabled { MINT } else { TEXT };
            ui.round(b, 6.0, bg);
            let label = if line.value.is_empty() {
                b.w - 16.0
            } else {
                b.w * 0.38
            };
            ui.text(
                rect(b.x + 8.0, b.y, label, b.h),
                line.label.trim(),
                if enabled { MINT } else { MUTED },
                bg,
            );
            let room = b.w - label - 22.0;
            if room > 0.0 {
                ui.text(rect(b.x + label + 15.0, b.y, room, b.h), &line.value, fg, bg);
            }
            ui.hits.push((b, Act::Bill(start + i)));
        }
        let y = r.y + r.h - 43.0;
        if self.workspace.from_find {
            ui.button(rect(r.x + 9.0, y, 68.0, 32.0), "Find", Act::Back, SOFT);
        }
        if total > n {
            ui.centered(
                rect(r.x + 78.0, y, r.w - 168.0, 32.0),
                &format!("{} - {} of {total}", start + 1, start + n),
                MUTED,
                BG,
            );
        }
        ui.button(
            rect(r.x + r.w - 86.0, y, 76.0, 32.0),
            "Ask",
            Act::Show("ask"),
            MINT,
        );
    }

    fn draw_ask_audio(&self, ui: &mut Frame, left: Rect, right: Rect, compact: bool) {
        use super::audio::{timer, Recording};

        let middle = rect(left.x + left.w + 5.0, left.y, right.x - left.x - left.w - 10.0, left.h);
        let label = if compact { "Record" } else { "Record audio" };
        let (button, action, status) = match &self.workspace.recording {
            Recording::Idle => (label, Act::Record, "1 min max".into()),
            Recording::Error(message) => (label, Act::Record, (*message).into()),
            Recording::Active(capture) => {
                let label = if compact { "Rec" } else { "Recording" };
                let time = timer(capture.duration_ms());
                ui.centered(middle, &format!("{label} {time}"), MINT, BG);
                ui.button(left, "Stop", Act::StopRecording, MINT);
                ui.button(right, "Cancel", Act::RemoveRecording, SOFT);
                return;
            }
            Recording::Ready(clip) => ("Remove", Act::RemoveRecording, format!("Audio {}", timer(clip.duration_ms()))),
        };
        ui.button(left, button, action, SOFT);
        ui.centered(middle, &status, MUTED, BG);
        ui.button(right, "Queue", Act::Send, MINT);
    }

    fn draw_ask(&self, ui: &mut Frame, at: Option<[f32; 2]>) {
        let n = self.workspace.requests.len().min(self.request_capacity());
        let width = self.panel_width("ask").min(self.viewport[0] - GAP * 2.0);
        let lines = ui.font.lines(&self.workspace.draft, width - 55.0);
        let rows = lines
            .len()
            .min(capacity(self.viewport[1] - TOP - 241.0 - px(n) * 35.0, 22.0, 4));
        let extra = px(rows - 1) * 22.0;
        let r = self.card(
            "ask",
            215.0 + extra + if n > 0 { 35.0 * px(n) + 31.0 } else { 0.0 },
            at,
            false,
        );
        ui.panel(r);
        ui.text(
            rect(r.x + 16.0, r.y + 8.0, r.w - 62.0, 28.0),
            &format!("Ask agent   /   {}", self.target_name()),
            TEXT,
            BG,
        );
        ui.close(rect(r.x + r.w - 41.0, r.y + 7.0, 32.0, 32.0));
        self.draw_agents(ui, rect(r.x + 12.0, r.y + 42.0, r.w - 24.0, 48.0));
        let field = rect(r.x + 12.0, r.y + 94.0, r.w - 24.0, 46.0 + extra);
        ui.round(field, 8.0, SOFT);
        for (i, line) in lines.iter().skip(lines.len() - rows).enumerate() {
            ui.text(
                rect(field.x + 12.0, field.y + px(i) * 22.0, r.w - 52.0, 46.0),
                if line.is_empty() {
                    "What should change?"
                } else {
                    line
                },
                if line.is_empty() { MUTED } else { TEXT },
                SOFT,
            );
        }
        let caret = ui.font.width(lines.last().copied().unwrap_or(""));
        ui.box_at(
            rect(field.x + 11.0 + caret, field.y + 13.0 + extra, 1.0, 20.0),
            MINT,
        );
        let y = r.y + 48.0 + extra;
        let compact = r.w < 390.0;
        let left = rect(field.x, y + 102.0, if compact { 78.0 } else { 126.0 }, 36.0);
        let w = if compact { 78.0 } else { 98.0 };
        let right = rect(field.x + field.w - w, left.y, w, left.h);
        self.draw_ask_audio(ui, left, right, compact);
        ui.text(
            rect(r.x + 16.0, y + 141.0, r.w - 119.0, 24.0),
            if compact { "Local queue" } else { "Local queue   /   This session" },
            MUTED,
            BG,
        );
        ui.centered(
            rect(right.x, y + 141.0, right.w, 24.0),
            &format!("{} / 500", self.workspace.draft.chars().count()),
            MUTED,
            BG,
        );
        if n > 0 {
            ui.text(
                rect(r.x + 16.0, y + 161.0, r.w - 32.0, 24.0),
                &format!("Pending   /   {}", self.workspace.requests.len()),
                MINT,
                BG,
            );
            let start = self.workspace.scroll.min(self.workspace.requests.len() - n);
            for i in 0..n {
                if let Some((id, text)) = self.pending_request(start + i) {
                    let y = y + 188.0 + px(i) * 35.0;
                    ui.text(rect(r.x + 16.0, y, r.w - 103.0, 31.0), &text, TEXT, BG);
                    ui.button(
                        rect(r.x + r.w - 82.0, y, 70.0, 30.0),
                        "Cancel",
                        Act::Cancel(id),
                        SOFT,
                    );
                }
            }
        }
    }

    fn draw_preview(&self, ui: &mut Frame, preview: &Preview) {
        let count = px(preview.sliders.len());
        let built_in = preview.choice.built_in();
        let header = if built_in { 67.0 } else { 96.0 };
        let actions = if built_in { 37.0 } else { 71.0 };
        let fixed = header + actions + 46.0;
        let dy = ((self.viewport[1] - fixed - 12.0) / count.max(1.0)).clamp(33.0, 59.0);
        let card = self.card("preview", fixed + dy * count, self.workspace.preview_origin, false);
        ui.panel(card);
        let x = card.x + 13.0;
        let width = card.w - 26.0;
        let half = (width - 6.0) * 0.5;
        ui.text(
            rect(x, card.y + 8.0, width - 36.0, 22.0),
            if built_in { preview.choice.label() } else { "Agent tool" },
            MINT,
            BG,
        );
        ui.text(
            rect(x, card.y + 30.0, width - 36.0, 23.0),
            if built_in { &preview.object } else { preview.choice.label() },
            TEXT,
            BG,
        );
        ui.close(rect(card.x + card.w - 42.0, card.y + 9.0, 31.0, 31.0));
        if preview.count > 1 {
            ui.button(
                rect(x, card.y + 58.0, half, 32.0),
                &preview.object,
                Act::ApplyAll(false),
                if preview.all { SOFT } else { MINT },
            );
            ui.button(
                rect(x + half + 6.0, card.y + 58.0, half, 32.0),
                &format!("All {} objects", preview.count),
                Act::ApplyAll(true),
                if preview.all { MINT } else { SOFT },
            );
        } else if !built_in {
            ui.text(rect(x, card.y + 55.0, width, 32.0), &preview.object, MUTED, BG);
        }
        Self::draw_sliders(ui, preview, rect(x, card.y + header, width, dy));
        let y = card.y + header + 2.0 + count * dy;
        ui.button(
            rect(x, y, half, 31.0),
            "Before",
            Act::Before(true),
            if preview.before { MINT } else { SOFT },
        );
        ui.button(
            rect(x + half + 6.0, y, half, 31.0),
            "After",
            Act::Before(false),
            if preview.before { SOFT } else { MINT },
        );
        if !built_in {
            ui.button(
                rect(x, y + 36.0, width, 30.0),
                if preview.pinned {
                    "Pinned to targets"
                } else {
                    "Pin tool to targets"
                },
                Act::Pin(!preview.pinned),
                if preview.pinned { MINT } else { BG },
            );
        }
        ui.button(rect(x, y + actions, half, 33.0), "Discard", Act::Finish(false), SOFT);
        ui.button(
            rect(x + half + 6.0, y + actions, half, 33.0),
            "Done",
            Act::Finish(true),
            MINT,
        );
    }

    fn draw_sliders(ui: &mut Frame, preview: &Preview, row: Rect) {
        let (x, width, dy) = (row.x, row.w, row.h);
        for (i, slider) in preview.sliders.iter().enumerate() {
            let y = row.y + px(i) * dy;
            ui.text(rect(x, y, width - 82.0, 20.0), &slider.label, TEXT, BG);
            ui.centered(
                rect(x + width - 80.0, y, 80.0, 20.0),
                &format!("{:.2}", slider.value),
                MINT,
                BG,
            );
            let t = super::super::px((slider.value - slider.min) / (slider.max - slider.min))
                .unwrap_or_default()
                .clamp(0.0, 1.0);
            let rail = rect(x + 5.0, y + dy * 0.66 + 3.0, width - 10.0, 4.0);
            ui.round(rail, 2.0, LINE);
            ui.round(rect(rail.x, rail.y, t * rail.w, 4.0), 2.0, MINT);
            ui.round(
                rect(rail.x + t * rail.w - 6.0, rail.y - 4.0, 12.0, 12.0),
                6.0,
                TEXT,
            );
            ui.hits.push((
                rect(x, y + 16.0, width, dy - 16.0),
                Act::Adjust(Track {
                    field: slider.field.clone(),
                    left: rail.x,
                    width: rail.w,
                    min: slider.min,
                    max: slider.max,
                }),
            ));
        }
    }

    pub(in crate::window) fn settings_area(&self) -> Option<Rect> {
        let h = self.viewport[1];
        let height = (h - TOP - 123.0).clamp(94.0, 322.0);
        (self.workspace.surface == Surface::Settings).then(|| {
            let area = self.place_panel("settings", rect(GAP, h - height - 120.0, self.panel_width("settings"), height + 106.0));
            rect(area.x + 6.0, area.y + 99.0, area.w - 12.0, height)
        })
    }

    fn draw_settings(&self, ui: &mut Frame) {
        let Some(area) = self.settings_area() else { return };
        let x = area.x;
        let y = area.y - 94.0;
        ui.panel(rect(x - 6.0, y - 5.0, area.w + 12.0, area.h + 106.0));
        ui.text(rect(x + 10.0, y, area.w - 60.0, 38.0), "Scene settings", TEXT, BG);
        ui.close(rect(x + area.w - 38.0, y + 2.0, 32.0, 32.0));
        let actions = [
            ("Docks", Act::Show("dock")),
            ("Meshes", Act::Meshes),
            ("Sun", Act::Command("select_sun")),
            (if self.hold { "Resume" } else { "Hold" }, Act::Command("hold")),
            ("Undo", Act::Command("undo")),
            ("Redo", Act::Command("redo")),
            ("Undo agent", Act::Command("undo_agent")),
        ];
        let step = ((area.w - 8.0) / px(actions.len())).min(127.0);
        for (i, (label, act)) in actions.into_iter().enumerate() {
            ui.button(
                rect(x + 4.0 + px(i) * step, y + 42.0, step - 4.0, 34.0),
                label,
                act,
                SOFT,
            );
        }
        ui.box_at(area, super::draw::Color::Rgb(crate::widgets::PANEL));
    }

    fn draw_note(&self, ui: &mut Frame) {
        let loading = self.mesh_load.status();
        let text = if self.live.save_error.is_some() {
            "Scene changes unsaved"
        } else if let Some(value) = loading.as_deref() {
            value
        } else if !self.live.note.is_empty() {
            &self.live.note
        } else if self.live.now_ms < self.workspace.until {
            &self.workspace.notice
        } else if !self.pulse.is_empty() {
            &self.note
        } else {
            return;
        };
        if text.is_empty() {
            return;
        }
        let [w, h] = self.viewport;
        let width = (ui.font.width(text) + 32.0).min(w - 32.0);
        let y = if self.workspace.surface == Surface::Move {
            h - 118.0
        } else {
            h - 54.0
        };
        let Some(r) = [(w - width) / 2.0, w - GAP - width, GAP]
            .map(|x| rect(x, y, width, 37.0))
            .into_iter()
            .find(|r| {
                !ui.hits
                    .iter()
                    .any(|(b, _)| b.x < r.x + r.w && b.x + b.w > r.x && b.y < r.y + r.h && b.y + b.h > r.y)
            })
        else {
            return;
        };
        ui.panel(r);
        ui.centered(rect(r.x + 8.0, r.y, width - 16.0, r.h), text, TEXT, BG);
    }
}

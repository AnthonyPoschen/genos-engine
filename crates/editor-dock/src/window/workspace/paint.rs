use super::super::{tools::Preview, EditorPaint, SceneHandle, Vec3};
use super::controls::{Act, Track};
use super::draw::{rect, Frame, BG, HOT, LINE, MINT, MUTED, SOFT, TEXT};
use super::{view_rect, Editor, Rect, Surface, Target};
use crate::widgets::px;

pub(super) const GAP: f32 = 14.0;
pub(super) const TOP: f32 = 68.0;
const ROW: f32 = 46.0;

struct Toolbar {
    bar: Rect,
    compact: bool,
    name_w: f32,
    find_w: f32,
    ask_w: f32,
    cells_w: f32,
    play_w: f32,
}

fn capacity(height: f32, step: f32, max: usize) -> usize {
    (1..=max).take_while(|n| px(*n) * step <= height).count().max(1)
}

impl Editor {
    pub(in crate::window) fn paint_workspace(&mut self, height: &dyn Fn(Vec3) -> Option<f32>) -> EditorPaint {
        let viewport = view_rect(self.viewport);
        let mut frame = self.workspace_frame();
        frame.show_overflow(self.viewport);
        let Frame {
            paints: rects,
            hits,
            ..
        } = frame;
        if self.playing() {
            return EditorPaint { rects, strokes: Vec::new(), viewport };
        }
        let mut strokes = self.pulse_strokes(viewport);
        if self.workspace.gizmos() {
            strokes.extend(self.live.gizmos.overlay().strokes);
        }
        let covers: Vec<_> = hits
            .into_iter()
            .filter_map(|(r, act)| matches!(act, Act::Block).then_some(r))
            .collect();
        strokes.extend(self.cell_strokes(height));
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
        EditorPaint {
            rects,
            strokes,
            viewport,
        }
    }

    pub(super) fn anchor(&self, h: SceneHandle) -> Option<[f32; 2]> {
        if self.playing() {
            return None;
        }
        if let Some(pixel) = self.icon_pixel(h) {
            return Some(pixel);
        }
        let point = self.scene.model_world_bounds(h).map_or_else(
            || self.scene.world_matrix(h).transform_point(self.pivot_offset(h)),
            |([x, y, z], _)| Vec3::new(x, y, z),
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
        self.draw_pin_lines(&mut ui);
        let preview = self.tool_preview().filter(|_| self.workspace.inline.is_none());
        if panel == Surface::Scene && preview.is_none() {
            self.draw_components(&mut ui);
        }
        if let Some(menu) = self.play_menu() {
            menu.draw(&mut ui, self.viewport[0]);
        }
        if self.workspace.host.is_none() {
            self.draw_bar(&mut ui);
        }
        self.draw_pins(&mut ui);
        if let Some(preview) = preview {
            self.draw_preview(&mut ui, &preview);
        } else {
            match panel {
                Surface::Scene if (self.selection.is_some() || self.assets.selected_path().is_some())
                    && !self.selection_pinned() => {
                    self.draw_selection(&mut ui, at, None);
                }
                Surface::Find => self.draw_find(&mut ui),
                Surface::Inspect => self.draw_inspect(&mut ui, at, None),
                Surface::Ask => self.draw_ask(&mut ui, at),
                Surface::Move => self.draw_move(&mut ui),
                Surface::Settings => self.draw_settings(&mut ui),
                Surface::Cells => self.draw_cells(&mut ui),
                Surface::Scene => (),
            }
        }
        if self.workspace.scene_ask {
            self.draw_ask(&mut ui, None);
        }
        self.draw_note(&mut ui);
        self.draw_submenu(&mut ui);
        ui
    }

    /// Draw the host's mode picker beside the configured toolbar. Return the
    /// button followed by the row bounds for pointer routing in the host.
    pub fn paint_modes(
        &self,
        open: bool,
        rows: &[(&str, bool)],
        error: Option<&str>,
    ) -> (Vec<genos_ui::Paint>, Vec<Rect>) {
        let mut ui = Frame::new(
            &self.workspace.font,
            self.live.last,
            self.custom.layout.theme,
        );
        let bar = self.toolbar_layout().bar;
        let mut x = bar.x + bar.w + GAP;
        let mut y = bar.y;
        if x + 108. > self.viewport[0] {
            x = (self.viewport[0] - 108.).max(0.);
            y += 54.;
        }
        let button = rect(x, y, 102., 44.);
        let mut hits = vec![button];
        ui.panel(button);
        let bg = if open || ui.hot(button) { SOFT } else { BG };
        ui.round(rect(x + 4., y + 4., 94., 36.), 7., bg);
        ui.text(rect(x + 14., y, 64., 44.), "Modes", TEXT, bg);
        for i in [0., 1., 2., 3.] {
            ui.box_at(
                rect(
                    x + 77. + i,
                    y + if open { 24. - i } else { 20. + i },
                    9. - 2. * i,
                    2.,
                ),
                MINT,
            );
        }
        if open {
            let x = x.min((self.viewport[0] - 212.).max(0.));
            let mut y = y + 54.;
            let height = 12. + 36. * px(rows.len()) + if error.is_some() { 54. } else { 0. };
            ui.panel(rect(x, y, 206., height));
            y += 6.;
            for &(label, selected) in rows {
                let r = rect(x + 6., y, 194., 35.);
                hits.push(r);
                let bg = if ui.hot(r) {
                    HOT
                } else if selected {
                    SOFT
                } else {
                    BG
                };
                ui.round(r, 6., bg);
                if selected {
                    ui.round(rect(x + 13., y + 14., 7., 7.), 3., MINT);
                }
                ui.text(
                    rect(x + 28., y, 168., 35.),
                    label,
                    if selected { MINT } else { TEXT },
                    bg,
                );
                y += 36.;
            }
            if let Some(message) = error {
                for line in ui.font.lines(message, 182.).iter().take(3) {
                    ui.text(rect(x + 12., y, 182., 18.), line, MINT, BG);
                    y += 18.;
                }
            }
        }
        (ui.paints, hits)
    }

    fn toolbar_layout(&self) -> Toolbar {
        let width = self.panel_width("toolbar");
        let play = self.play_command();
        let play_w = if play.is_some() { 64. } else { 0. };
        let compact = width - play_w < 425.;
        let pending = self.workspace.requests.len();
        let find_w = if compact { 75. } else { 124. };
        let ask_w = if pending == 0 { 54. } else { 77. };
        let cells_w = 58.0;
        let controls = find_w + ask_w + cells_w + 54.0 + play_w;
        let room = (width - controls).max(38.0);
        let name_w = if play.is_some() { room } else { (self.workspace.font.width(self.scene_label()) + 51.0).min(room) };
        let bar = self.place_panel("toolbar", rect(GAP, GAP, name_w + controls, 44.0));
        Toolbar { bar, compact, name_w, find_w, ask_w, cells_w, play_w }
    }

    fn draw_bar(&self, ui: &mut Frame) {
        let Toolbar { bar, compact, name_w, find_w, ask_w, cells_w, play_w } = self.toolbar_layout();
        let play = self.play_command();
        let pending = self.workspace.requests.len();
        let ask = if pending == 0 {
            "Ask".to_owned()
        } else {
            format!("Ask  {pending}")
        };
        let name = self.scene_label();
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
            ui.text(rect(x + 76.0, y, 46.0, 34.0), "Ctrl F", MUTED, bg);
        }
        ui.hits.push((find, Act::Show("find")));
        let x = x + find_w;
        ui.button(
            rect(x, y, ask_w, 34.0),
            &ask,
            Act::AskScene,
            if pending > 0 || self.workspace.scene_ask { MINT } else { BG },
        );
        let x = x + ask_w + 5.0;
        let cells = rect(x, y, cells_w - 4.0, 34.0);
        let cells_bg = if ui.hot(cells)
            || self.workspace.surface == Surface::Cells
            || !self.workspace.marked.is_empty()
        {
            SOFT
        } else {
            BG
        };
        ui.round(cells, 7.0, cells_bg);
        ui.text(rect(x + 8.0, y, cells_w - 16.0, 34.0), "Cells", TEXT, cells_bg);
        ui.hits.push((cells, Act::Show("cells")));
        let x = x + cells_w;
        let settings = rect(x, y, 40.0, 34.0);
        if ui.hot(settings) || self.workspace.surface == Surface::Settings {
            ui.round(settings, 7.0, SOFT);
        }
        for (offset, knob) in [(12.0, 16.0), (21.0, 24.0)] {
            ui.box_at(rect(x + 11.0, y + offset, 18.0, 2.0), MUTED);
            ui.round(rect(x + knob - 2.0, y + offset - 2.0, 4.0, 6.0), 1.0, TEXT);
        }
        ui.hits.push((settings, Act::Show("settings")));
        if let Some(command) = play {
            let button = rect(bar.x + bar.w - play_w, y, play_w - 5., 34.);
            ui.button(button, command.label, Act::Command(command.id), MINT);
        }
        if self.hold {
            ui.button(
                rect(self.viewport[0] - 111.0, GAP, 97.0, 36.0),
                "Resume",
                Act::Command("hold"),
                MINT,
            );
        }
    }

    pub(super) fn panel_width(&self, name: &str) -> f32 {
        let max = (self.viewport[0] - GAP * 2.0).max(1.);
        self.custom.layout.panels.get(name).and_then(|p| p.width).unwrap_or(max).min(max)
    }

    pub(super) fn place_panel(&self, name:&str, mut area: Rect) -> Rect {
        if let Some(panel) = self.custom.layout.panels.get(name) {
            area.x = panel.x.unwrap_or(area.x).min(self.viewport[0]-area.w-4.).max(0.);
            area.y = panel.y.unwrap_or(area.y).min(self.viewport[1]-area.h-4.).max(0.);
        }
        area
    }

    // Reserve the toolbar composer while its owner moves, records or inspects.
    pub(super) fn beside_ask(&self, mut area: Rect) -> Rect {
        if !self.workspace.scene_ask {
            return area;
        }
        let ask = self.toolbar_ask_rect();
        if !super::pins::overlap(area, ask) {
            return area;
        }
        if ask.y + ask.h + area.h + 2. * GAP <= self.viewport[1] {
            area.y = ask.y + ask.h + GAP;
        } else if ask.x + ask.w + area.w + 2. * GAP <= self.viewport[0] {
            area.x = ask.x + ask.w + GAP;
        } else {
            area.y = (self.viewport[1] - area.h - 4.).max(TOP);
        }
        area
    }

    pub(super) fn card(&self, name: &str, height: f32, at: Option<[f32; 2]>, attached: bool) -> Rect {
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
        let min_y = TOP;
        let area = self.place_panel(name, rect(
            left.min(right).max(GAP),
            top.max(min_y).min(h - height - GAP).max(4.0),
            width,
            height,
        ));
        self.card_position(area)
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

    pub(super) fn space_below_ask(&self, name: &str) -> f32 {
        if self.workspace.scene_ask {
            let ask = self.toolbar_ask_rect();
            if ask.x + ask.w + 2. * GAP + self.panel_width(name) > self.viewport[0] {
                return (self.viewport[1]-ask.y-ask.h-2.*GAP).max(0.);
            }
        }
        self.viewport[1]-TOP
    }

    pub(super) fn page_size(&self) -> usize {
        capacity(self.space_below_ask("find") - 164.0, ROW, 8)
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
        let area = self.beside_ask(self.place_panel("find", rect(GAP, TOP, width, height)));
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

    pub(super) fn tool_capacity(&self) -> usize {
        capacity(self.viewport[1] - TOP - 120.0, 37.0, 8)
    }
    pub(super) fn request_capacity(&self) -> usize {
        capacity(self.viewport[1] - TOP - 215.0, 35.0, 4)
    }

    pub(super) fn scroll_limit(&self) -> usize {
        match self.workspace.surface {
            Surface::Scene => self.selection_tools().len().saturating_sub(self.tool_capacity()),
            Surface::Inspect => self.inspector(None).limit,
            Surface::Ask => self
                .workspace
                .requests
                .len()
                .saturating_sub(self.request_capacity()),
            Surface::Settings => self.settings_limit(),
            Surface::Cells => self.group_count().saturating_sub(self.group_capacity()),
            Surface::Move | Surface::Find => 0,
        }
    }

    fn ask_size(&self) -> (usize, f32, f32) {
        let count = self.workspace.requests.len();
        let n = count.min(self.request_capacity());
        let width = self.panel_width("ask") - 24.;
        let top = 44. + self.roster_height();
        let pending = if n == 0 { 0. } else { 9. + px(n) * 35. };
        let extra = if self.composer_status() { 32. } else { 0. };
        let lines = self.workspace.font.lines(&self.workspace.draft, width - 108.);
        let room = self.viewport[1] - TOP - top - pending - extra - 56.;
        let rows = lines.len().min(capacity(room, 22., 4));
        let height = 50. + px(rows - 1) * 22. + extra;
        (rows, height, top + height + pending + 12.)
    }

    pub(super) fn toolbar_ask_rect(&self) -> Rect {
        let (_, _, height) = self.ask_size();
        let bar = self.place_panel("toolbar", rect(GAP, GAP, self.panel_width("toolbar"), 44.));
        let width = self.panel_width("ask");
        self.place_panel("ask", rect(bar.x.min(self.viewport[0]-width-GAP).max(0.), bar.y+54., width, height))
    }

    fn draw_ask(&self, ui: &mut Frame, at: Option<[f32; 2]>) {
        let (rows, height, total) = self.ask_size();
        let count = self.workspace.requests.len();
        let n = count.min(self.request_capacity());
        let width = self.panel_width("ask") - 24.;
        let lines = ui.font.lines(&self.workspace.draft, width - 108.);
        let top = 44. + self.roster_height();
        let r = if self.workspace.scene_ask {
            self.toolbar_ask_rect()
        } else {
            self.card("ask", total, at, false)
        };
        let field = rect(r.x + 12., r.y + top, width, height);
        let inset = if self.workspace.scene_ask {
            ui.panel(r);
            16.
        } else {
            self.panel_header(ui, r, None);
            ui.back(r, Act::Back);
            48.
        };
        ui.text(
            rect(r.x + inset, r.y + 8., r.w - inset - 46., 28.),
            &self.ask_title(ui.hot(super::composer::mic_button(field))),
            TEXT,
            BG,
        );
        let close = rect(r.x + r.w - 41., r.y + 7., 32., 32.);
        if !self.workspace.walking() && self.workspace.scene_ask {
            ui.dismiss(close, Act::AskScene);
        } else if !self.workspace.scene_ask {
            ui.close(close);
        }
        self.draw_agents(ui, rect(r.x + 12., r.y + 38., width, top - 38.));
        self.draw_composer(ui, field, &lines[lines.len()-rows..]);
        let scroll = if self.workspace.scene_ask { self.workspace.ask_scroll } else { self.workspace.scroll };
        let start = scroll.min(count - n);
        for i in 0..n {
            if let Some((id, text)) = self.pending_request(start + i) {
                let y = field.y + field.h + 9. + px(i) * 35.;
                ui.text(rect(r.x + 16., y, r.w - 70., 32.), &text, TEXT, BG);
                ui.dismiss(rect(r.x + r.w - 43., y, 32., 32.), Act::Cancel(id));
            }
        }
    }

    pub(super) fn light_row_height(&self) -> f32 {
        ((self.viewport[1] - 162.) / 2.).clamp(33., 59.)
    }

    pub(super) fn preview_title(&self, ui: &mut Frame, r: Rect, preview: &Preview, pin: Option<SceneHandle>) {
        let built_in = preview.choice.built_in();
        let width = r.w - if built_in { 126. } else { 94. };
        ui.text(
            rect(r.x + 48., r.y + 8., width, 22.),
            if built_in { preview.choice.label() } else { "Agent tool" },
            MINT, BG,
        );
        let name = rect(r.x + 48., r.y + 30., width, 23.);
        if let Some(h) = pin {
            self.draw_object_name(ui, name, h);
        } else {
            ui.text(name, if built_in { &preview.object } else { preview.choice.label() }, TEXT, BG);
        }
    }

    fn draw_preview(&self, ui: &mut Frame, preview: &Preview) {
        let count = px(preview.sliders.len());
        let built_in = preview.choice.built_in();
        let header = if built_in { 67.0 } else { 96.0 };
        let actions = if preview.pin.is_none() { 37.0 } else { 71.0 };
        let fixed = header + actions + 46.0;
        let dy = if built_in { self.light_row_height() } else {
            ((self.viewport[1] - fixed - 12.0) / count.max(1.0)).clamp(33.0, 59.0)
        };
        let card = self.card("preview", fixed + dy * count, self.workspace.preview_origin, false);
        self.panel_header(ui, card, None);
        ui.back(card, Act::Back);
        self.card_buttons(ui, card, None, built_in);
        self.preview_title(ui, card, preview, None);
        let x = card.x + 13.0;
        let width = card.w - 26.0;
        let half = (width - 6.0) * 0.5;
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
        if let Some(pinned) = preview.pin {
            ui.button(
                rect(x, y + 36.0, width, 30.0),
                if pinned {
                    "Pinned to targets"
                } else {
                    "Pin tool to targets"
                },
                Act::Pin(!pinned),
                if pinned { MINT } else { BG },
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
        for (i, slider) in preview.sliders.iter().enumerate() {
            Self::draw_slider(ui, slider, Rect { y: row.y + px(i) * row.h, ..row }, None, 0.);
        }
    }

    pub(super) fn draw_slider(ui: &mut Frame, slider: &super::super::tools::Slider, row: Rect, pinned: Option<SceneHandle>, step: f64) {
            let (x,y,width,dy) = (row.x,row.y,row.w,row.h);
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
            let track = Track {
                    field: slider.field.clone(),
                    step,
                    left: rail.x,
                    width: rail.w,
                    min: slider.min,
                    max: slider.max,
            };
            let action = match pinned {
                Some(h) => Act::Panel(h, super::pins::Action::Adjust(track)),
                None => Act::Adjust(track),
            };
            ui.hits.push((rect(x, y + 16.0, width, dy - 16.0), action));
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
        } else if let Some(preview) = &self.live.cam.preview {
            preview
        } else {
            self.draw_camera_hint(ui);
            return;
        };
        if text.is_empty() {
            return;
        }
        if let Some(r) = self.note_rect(ui, ui.font.width(text) + 32.0) {
            ui.panel(r);
            ui.centered(rect(r.x + 8.0, r.y, r.w - 16.0, r.h), text, TEXT, BG);
        }
    }

    fn draw_camera_hint(&self, ui: &mut Frame) {
        let orbit = self.orbiting();
        let walking = self.live.cam.walking();
        let drive = self.live.cam.drive;
        if drive.is_none() && !orbit && !walking && self.live.now_ms >= self.live.cam.hint_until {
            return;
        }
        let mode = if orbit { "Orbit" } else if walking { "Walk" } else { "Free" };
        let speed = self.live.cam.speed_mps();
        let precision = usize::from(speed < 100.0) + usize::from(speed < 10.0);
        let label = match drive {
            Some((speed, _)) => format!("Drive  {:.0} km/h", speed * 3.6),
            None => format!("{mode}  {speed:.precision$} m/s"),
        };
        let speed_width = ui.font.width("Orbit  8888 m/s") + 28.0;
        let hints: &[&str] = if drive.is_some() {
            &["WASD / IJKL    Space brake    C camera    R reset    V exit", "Space brake    C view    R reset    V exit", "C view    V exit"]
        } else if orbit {
            &["Esc to unfocus", "Esc"]
        } else if walking {
            &["G fly    Hold Shift faster    Ctrl slower    +/- fine    0 reset", "G fly    Shift / Ctrl    +/-    0 reset", "G fly"]
        } else if self.live.cam.ground.is_some() {
            &["G walk    Hold Shift faster    Ctrl slower    +/- fine    0 reset", "G walk    Shift / Ctrl    +/-    0 reset", "G walk"]
        } else {
            &["Hold Shift faster    Ctrl slower    +/- fine    0 reset", "Shift / Ctrl    +/-    0 reset", "+/-    0 reset"]
        };
        let parked = drive.is_none() && self.live.cam.vehicle_available && self.viewport_keys();
        let enter = match (parked, drive.is_some(), self.live.cam.hatch_opening) {
            (true, _, Some(_)) => "V drive    H hatch    ",
            (true, _, None) => "V drive    ",
            (_, true, Some(_)) => "H hatch    ",
            _ => "",
        };
        let mut condition = String::new();
        if drive.is_some() {
            for (pair, labels) in [
                (self.live.cam.condition, ["Guard", "Engine"]),
                (self.live.cam.rear_condition, ["Rear bumper", "Rear drive"]),
            ] {
                if let Some([a, b]) = pair.filter(|v| v[0] < 1. || v[1] < 1.) {
                    use std::fmt::Write;
                    let _ = write!(
                        condition, "{} {:.0}%    {} {:.0}%    ",
                        labels[0], a * 100., labels[1], b * 100.
                    );
                }
            }
        }
        condition.push_str(enter);
        let enter = condition.as_str();
        let enter_width = ui.font.width(enter);
        for hint in hints {
            let width = speed_width + enter_width + ui.font.width(hint) + 32.0;
            if width > self.viewport[0] - 32.0 {
                continue;
            }
            if let Some(r) = self.note_rect(ui, width) {
                ui.round(r, 11.0, BG);
                ui.centered(rect(r.x, r.y, speed_width, r.h), &label, MINT, BG);
                ui.box_at(rect(r.x + speed_width, r.y + 9., 1., 19.), LINE);
                let keys = rect(r.x + speed_width, r.y, width - speed_width, r.h);
                if enter.is_empty() {
                    ui.centered(keys, hint, TEXT, BG);
                } else {
                    ui.centered(keys, &format!("{enter}{hint}"), TEXT, BG);
                }
                return;
            }
        }
        let (compact, width) = if parked {
            let keys = format!("{enter}{}", hints.last().copied().unwrap_or_default());
            let width = ui.font.width(&keys) + 32.;
            (keys, width)
        } else {
            (label, speed_width)
        };
        if let Some(r) = self.note_rect(ui, width) {
            ui.round(r, 11.0, BG);
            ui.centered(r, &compact, MINT, BG);
        }
    }

    fn note_rect(&self, ui: &Frame, width: f32) -> Option<Rect> {
        let [w, h] = self.viewport;
        let width = width.min(w - 32.0);
        let y = if self.workspace.surface == Surface::Move {
            h - 118.0
        } else {
            h - 54.0
        };
        [(w - width) / 2.0, w - GAP - width, GAP]
            .map(|x| rect(x, y, width, 37.0))
            .into_iter()
            .find(|r| {
                !ui.hits
                    .iter()
                    .any(|(b, _)| b.x < r.x + r.w && b.x + b.w > r.x && b.y < r.y + r.h && b.y + b.h > r.y)
            })
    }
}

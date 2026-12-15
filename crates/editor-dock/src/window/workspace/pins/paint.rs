use super::{
    pin_button, rect, Act, Action, Editor, Frame, Panel, SceneHandle, BG, LINE, MINT, MUTED, SOFT,
    TEXT,
};

impl Editor {
    // Draw under the panels. A moving camera changes the endpoint, never the panel origin.
    pub(in crate::window::workspace) fn draw_pin_lines(&self, ui: &mut Frame) {
        for panel in &self.tools.panels {
            let Some([x, y]) = self.anchor(panel.handle) else {
                continue;
            };
            let r = self.pin_rect(panel.handle, panel.origin);
            Self::panel_link(ui, r, [x, y], self.selection == Some(panel.handle));
        }
    }

    pub(in crate::window::workspace) fn panel_link(
        ui: &mut Frame,
        r: super::Rect,
        [x, y]: [f32; 2],
        active: bool,
    ) {
        if r.contains(x, y) || r.w < 32. {
            return;
        }
        let ink = if active { MINT } else { MUTED };
        let anchor_x = x.clamp(r.x + 16., r.x + r.w - 16.);
        let anchor_y = y.clamp(r.y + 20., r.y + r.h - 20.);
        // A short elbow leaves the nearest edge and meets the projected icon.
        let side = x < r.x || x > r.x + r.w;
        let (elbow_x, elbow_y) = if side { (x, anchor_y) } else { (anchor_x, y) };
        let dx = x - anchor_x;
        let dy = y - anchor_y;
        let hx = if side { anchor_y } else { y };
        let vx = if side { x } else { anchor_x };
        ui.box_at(rect(x.min(anchor_x), hx, dx.abs() + 1., 1.), ink);
        ui.box_at(rect(vx, y.min(anchor_y), 1., dy.abs() + 1.), ink);
        ui.round(rect(elbow_x - 1., elbow_y - 1., 3., 3.), 1., ink);
        ui.round(rect(x - 4., y - 4., 9., 9.), 4., BG);
        ui.round(rect(x - 2., y - 2., 5., 5.), 2., ink);
    }

    pub(in crate::window::workspace) fn draw_pins(&self, ui: &mut Frame) {
        for panel in &self.tools.panels {
            self.draw_pinned(ui, panel);
        }
    }

    fn draw_pinned(&self, ui: &mut Frame, panel: &Panel) {
        let h = panel.handle;
        let r = self.pin_rect(h, panel.origin);
        let active = self.selection == Some(h);
        let kind = self.kind_of(Some(h)).unwrap_or("object");
        ui.panel(r);
        let head = rect(r.x, r.y, r.w, 48.);
        ui.hits.push((head, Act::Panel(h, Action::Header)));
        let ink = if active {
            MINT
        } else if ui.hot(head) {
            TEXT
        } else {
            MUTED
        };
        for dx in [12., 17.] {
            for dy in [16., 22., 28.] {
                ui.round(rect(r.x + dx, r.y + dy, 3., 3.), 1., ink);
            }
        }
        self.draw_object_name(ui, rect(r.x + 30., r.y + 8., r.w - 108., 30.), h);
        pin_button(
            ui,
            rect(r.x + r.w - 74., r.y + 8., 30., 30.),
            h,
            Action::Unpin,
        );
        ui.dismiss(
            rect(r.x + r.w - 39., r.y + 8., 30., 30.),
            Act::Panel(h, Action::Close),
        );
        ui.box_at(
            rect(r.x + 12., r.y + 46., r.w - 24., 1.),
            if active { MINT } else { LINE },
        );
        if kind == "light" {
            let current = if self.workspace.inline == Some(h) {
                self.tool_preview()
            } else {
                self.cached_light(panel)
            };
            let preview = current.unwrap_or_else(|| self.light_controls(h));
            Self::draw_sliders(
                ui,
                &preview,
                rect(r.x + 14., r.y + 55., r.w - 28., (r.h - 99.) * 0.5),
                Some(h),
            );
        } else {
            let position = self.world_of(h).map_or_else(
                || kind.to_owned(),
                |[x, y, z]| format!("{kind}    /    {x:.2}  {y:.2}  {z:.2}"),
            );
            ui.text(
                rect(r.x + 14., r.y + 49., r.w - 28., 28.),
                &position,
                MUTED,
                BG,
            );
        }
        self.pin_actions(ui, h, r);
    }

    fn pin_actions(&self, ui: &mut Frame, h: SceneHandle, r: super::Rect) {
        let y = r.y + r.h - 42.;
        let w = (r.w - 32.) / 3.;
        for (i, (label, action)) in [
            ("Inspect", Action::Inspect),
            ("Move", Action::Move),
            ("Ask", Action::Ask),
        ]
        .into_iter()
        .enumerate()
        {
            let button = rect(r.x + 10. + (w + 6.) * crate::widgets::px(i), y, w, 32.);
            if matches!(action, Action::Ask) && self.workspace.scene_ask {
                ui.round(button, 7., SOFT);
                ui.centered(button, label, MUTED, SOFT);
            } else {
                ui.button(button, label, Act::Panel(h, action), SOFT);
            }
        }
    }
}

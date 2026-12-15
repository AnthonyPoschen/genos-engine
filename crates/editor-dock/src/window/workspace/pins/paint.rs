use super::{rect, Act, Action, Editor, Frame, Page, Panel, Surface, BG, MINT, MUTED};

impl Editor {
    // Draw under the panels. A moving camera changes the endpoint, never the panel origin.
    pub(in crate::window::workspace) fn draw_pin_lines(&self, ui: &mut Frame) {
        for panel in &self.tools.panels {
            let Some([x, y]) = self.anchor(panel.handle) else {
                continue;
            };
            let r = self.pin_rect(panel);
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
            if Some(panel.handle) == self.single_object()
                && (matches!(self.workspace.surface, Surface::Ask | Surface::Inspect)
                    || self.tools.active() && self.workspace.inline.is_none())
            {
                continue;
            }
            match panel.page {
                Page::Selection => self.draw_selection(ui, None, Some(panel)),
                Page::Inspect => self.draw_inspect(ui, None, Some(panel)),
                Page::Light { .. } => self.draw_pinned_light(ui, panel),
            }
        }
    }

    fn draw_pinned_light(&self, ui: &mut Frame, panel: &Panel) {
        let h = panel.handle;
        let r = self.pin_rect(panel);
        self.panel_header(ui, r, Some(h));
        ui.back(r, Act::Panel(h, Action::Back));
        self.card_buttons(ui, r, Some(h), true);
        let current = if self.workspace.inline == Some(h) {
            self.tool_preview()
        } else {
            self.cached_light(panel)
        };
        let preview = current.unwrap_or_else(|| self.light_controls(h));
        self.preview_title(ui, r, &preview, Some(h));
        Self::draw_sliders(
            ui,
            &preview,
            rect(r.x + 13., r.y + 67., r.w - 26., self.light_row_height()),
            Some(h),
        );
    }
}

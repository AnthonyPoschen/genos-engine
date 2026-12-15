//! A pinned object and the current selection use the same pages and hit targets.
use super::super::SceneHandle;
use super::controls::Act;
use super::draw::{rect, Frame, BG, HOT, MINT, MUTED, SOFT, TEXT};
use super::pins::{Action, Panel};
use super::{Editor, Rect};
use crate::widgets::px;

fn on_card(pin: Option<SceneHandle>, current: Act, action: Action) -> Act {
    pin.map_or(current, |h| Act::Panel(h, action))
}

impl Editor {
    pub(super) fn selection_height(&self, tools: usize) -> f32 {
        98. + px(tools.min(self.tool_capacity())) * 37.
    }

    pub(super) fn inspect_height(&self, rows: usize) -> f32 {
        101. + px(rows.min(self.bill_capacity_visible())) * 32.
    }

    fn card_name(&self, ui: &mut Frame, r: Rect, pin: Option<SceneHandle>) {
        if let Some(h) = pin {
            self.draw_object_name(ui, r, h);
        } else {
            self.draw_selection_name(ui, r);
        }
    }

    pub(super) fn draw_selection(
        &self,
        ui: &mut Frame,
        at: Option<[f32; 2]>,
        panel: Option<&Panel>,
    ) {
        let pin = panel.map(|p| p.handle);
        let subject = pin.or(self.selection);
        let single = pin.or_else(|| self.single_object());
        let tools = self.tools_for(subject);
        let limit = tools.len().min(self.tool_capacity());
        let offset = panel
            .map_or(self.workspace.scroll, |p| p.scroll)
            .min(tools.len() - limit);
        let r = panel.map_or_else(
            || self.card("selection", self.selection_height(tools.len()), at, true),
            |p| self.pin_rect(p),
        );
        if let Some(anchor) = at {
            Self::panel_link(ui, r, anchor, true);
        }
        self.panel_header(ui, r, pin);
        ui.round(rect(r.x + 12.0, r.y + 10.0, 34.0, 34.0), 8.0, SOFT);
        let kind = self.kind_of(subject).unwrap_or("asset");
        let inset = if single.is_some() { 134. } else { 100. };
        let key = match kind {
            "light" => "L",
            "wall" => "W",
            "solid" => "S",
            "model" => "M",
            "floor" => "F",
            _ => "A",
        };
        ui.centered(rect(r.x + 12.0, r.y + 10.0, 34.0, 34.0), key, MINT, SOFT);
        self.card_name(ui, rect(r.x + 57., r.y + 5., r.w - inset, 23.), pin);
        let model = single
            .filter(|_| kind == "model")
            .and_then(|h| {
                self.scene
                    .models()
                    .find(|(id, _)| *id == h)
                    .map(|(_, m)| m.name.as_str())
            })
            .filter(|name| !name.is_empty());
        let detail = if let Some(source) = model {
            format!("model   /   {source}")
        } else if tools.len() > limit {
            format!("{kind}   /   {} tools", tools.len())
        } else {
            format!("{kind}   /   {}", self.scene_label())
        };
        ui.text(
            rect(r.x + 57.0, r.y + 26.0, r.w - inset, 19.0),
            &detail,
            MUTED,
            BG,
        );
        self.card_buttons(ui, r, pin, true);
        let w = (r.w - 32.) / 3.;
        let y = r.y + 53.0;
        ui.button(
            rect(r.x + 10.0, y, w, 34.0),
            "Inspect",
            on_card(pin, Act::Show("inspect"), Action::Inspect),
            SOFT,
        );
        if subject.is_some() {
            ui.button(
                rect(r.x + w + 16.0, y, w, 34.0),
                "Move",
                on_card(pin, Act::Gizmo("translate"), Action::Move),
                SOFT,
            );
        } else {
            ui.button(
                rect(r.x + w + 16.0, y, w, 34.0),
                "Find",
                Act::Show("find"),
                SOFT,
            );
        }
        let ask = rect(r.x + 2.0 * w + 22.0, y, w, 34.0);
        if self.workspace.scene_ask {
            ui.round(ask, 7., SOFT);
            ui.centered(ask, "Ask", MUTED, SOFT);
        } else {
            ui.button(
                ask,
                "Ask",
                on_card(pin, Act::Show("ask"), Action::Ask),
                MINT,
            );
        }
        for (i, tool) in tools.iter().skip(offset).take(limit).enumerate() {
            ui.button(
                rect(r.x + 10.0, y + 40.0 + px(i) * 37.0, r.w - 20.0, 32.0),
                tool.label(),
                pin.map_or_else(
                    || Act::Start(tool.clone()),
                    |h| Act::Panel(h, Action::Start(tool.clone())),
                ),
                SOFT,
            );
        }
    }

    pub(super) fn draw_inspect(&self, ui: &mut Frame, at: Option<[f32; 2]>, panel: Option<&Panel>) {
        let pin = panel.map(|p| p.handle);
        let bill = pin.map_or_else(|| self.bill(), |h| self.bill_for(Some(h), 1));
        let total = bill.len();
        let n = total.min(self.bill_capacity_visible());
        let start = panel
            .map_or(self.workspace.scroll, |p| p.scroll)
            .min(total - n);
        let r = panel.map_or_else(
            || self.card("inspect", self.inspect_height(total), at, false),
            |p| self.pin_rect(p),
        );
        self.panel_header(ui, r, pin);
        ui.back(r, on_card(pin, Act::Back, Action::Back));
        self.card_name(ui, rect(r.x + 48., r.y + 8., r.w - 126., 32.), pin);
        self.card_buttons(ui, r, pin, true);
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
                ui.text(
                    rect(b.x + label + 15.0, b.y, room, b.h),
                    &line.value,
                    fg,
                    bg,
                );
            }
            ui.hits.push((
                b,
                on_card(pin, Act::Bill(start + i), Action::Bill(start + i)),
            ));
        }
        let y = r.y + r.h - 43.0;
        if pin.is_none() && self.workspace.from_find {
            ui.button(
                rect(r.x + 9.0, y, 68.0, 32.0),
                "Find",
                Act::Show("find"),
                SOFT,
            );
        }
        if total > n {
            ui.centered(
                rect(r.x + 78.0, y, r.w - 168.0, 32.0),
                &format!("{} - {} of {total}", start + 1, start + n),
                MUTED,
                BG,
            );
        }
        if !self.workspace.scene_ask {
            ui.button(
                rect(r.x + r.w - 86.0, y, 76.0, 32.0),
                "Ask",
                on_card(pin, Act::Show("ask"), Action::Ask),
                MINT,
            );
        }
    }
}

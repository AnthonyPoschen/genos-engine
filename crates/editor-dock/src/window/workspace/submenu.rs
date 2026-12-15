//! One transient child per workspace. Its key identifies a particular control,
//! including the instance on a pin. Its bounds come from that control each frame.
mod layout;
mod outline;

use super::super::custom::{Component, Kind, MenuMode, MenuSide, Submenu};
use super::super::{EditorInput, EditorKey, SceneHandle};
use super::controls::Act;
use super::draw::{rect, Frame, BG, MINT, SOFT, TEXT};
use super::palette::Palette;
use super::pins::Action;
use super::{Editor, Rect};
use crate::widgets::px;
use genos_json::{array, float, object, string, Value};
pub(super) use layout::Layout;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Key {
    id: String,
    binding: String,
    owner: Option<SceneHandle>,
}

#[derive(Clone, Debug)]
pub(super) struct Trigger {
    key: Key,
    parent: Rect,
    shell: std::ops::Range<usize>,
    options: Submenu,
    header: f32,
}

impl Trigger {
    pub fn action(ui: &Frame, c: &Component, owner: Option<SceneHandle>) -> Act {
        let Some((parent, shell)) = ui.parent.clone() else {
            return Act::Block;
        };
        let trigger = Box::new(Self {
            key: Key {
                id: c.id.clone(),
                binding: c.bind.clone(),
                owner,
            },
            parent,
            shell,
            options: c.submenu.unwrap_or_default(),
            header: if c.settings { 46. } else { 0. },
        });
        if let Some(h) = owner {
            Act::Panel(h, Action::Menu(trigger))
        } else {
            Act::Menu(trigger)
        }
    }

    pub fn label(&self) -> &str {
        if self.key.binding == "selection.color" {
            "open color picker"
        } else {
            &self.key.binding
        }
    }
}

pub(super) struct Open {
    key: Key,
    preferred: MenuSide,
    pub palette: Option<Palette>,
    dragged: Option<(Layout, [f32; 2])>,
    scroll: usize,
}

impl Open {
    pub fn belongs_to(&self, component: &Component, owner: Option<SceneHandle>) -> bool {
        self.key.id == component.id && self.key.owner == owner && self.key.binding == component.bind
    }

    pub fn binding(&self) -> &str {
        &self.key.binding
    }

    fn trigger(&self, frame: &Frame) -> Option<(Rect, Trigger)> {
        frame.hits.iter().rev().find_map(|(r, act)| {
            let (Act::Menu(t) | Act::Panel(_, Action::Menu(t))) = act else {
                return None;
            };
            (self.key == t.key).then(|| (*r, (**t).clone()))
        })
    }
}

fn bounds(r: Rect) -> Value {
    array([r.x, r.y, r.w, r.h].map(|v| float(f64::from(v))).into())
}

const STEP: f32 = 35.;
const HEADER: f32 = 44.;

fn visible_choices(height: f32, count: usize) -> usize {
    (1..=count.min(8))
        .take_while(|i| HEADER + px(*i) * STEP + 6. <= height)
        .count()
}

impl Editor {
    pub(super) fn open_submenu(&mut self, t: Trigger) -> Result<(), String> {
        let palette = if t.key.binding == "selection.color" {
            let h = t
                .key
                .owner
                .or(self.selection)
                .ok_or("Select a light first")?;
            Some(self.open_palette(h)?)
        } else {
            None
        };
        // Decide away from the subject once. Crossing its icon during a drag
        // must not swap the two sides of the menu.
        let preferred = if t
            .key
            .owner
            .and_then(|h| self.anchor(h))
            .is_some_and(|[x, _]| x > t.parent.x + t.parent.w * 0.5)
        {
            MenuSide::Left
        } else {
            MenuSide::Right
        };
        self.workspace.submenu = Some(Open {
            key: t.key,
            preferred,
            palette,
            scroll: 0,
            dragged: None,
        });
        Ok(())
    }

    pub(super) fn dismiss_submenu(&mut self) -> Result<(), String> {
        if let Some(p) = self.workspace.submenu.take().and_then(|m| m.palette) {
            if p.drag.is_some() && self.workspace.inline == Some(p.handle) {
                self.finish_tool(false)?;
            }
        }
        Ok(())
    }

    // A live UI change can remove the parent or the row during a drag.
    pub(in crate::window) fn sync_submenu(&mut self) -> Result<(), String> {
        if let Some(menu) = self.workspace.submenu.as_mut() {
            menu.dragged = None;
        }
        if self.workspace.submenu.is_some() && self.workspace_frame().submenu.is_none() {
            self.dismiss_submenu()?;
        }
        Ok(())
    }

    pub(super) fn submenu_json(&self) -> Value {
        let Some(menu) = &self.workspace.submenu else {
            return Value::Null;
        };
        let Some(layout) = self.workspace_frame().submenu else {
            return Value::Null;
        };
        let mode = match layout.mode {
            MenuMode::Attached => "attached",
            MenuMode::Page => "page",
            MenuMode::Floating => "floating",
            MenuMode::Fixed => "fixed",
        };
        let side = match layout.side {
            MenuSide::Left => "left",
            MenuSide::Right => "right",
            MenuSide::Above => "above",
            MenuSide::Below => "below",
            MenuSide::Auto if layout.mode == MenuMode::Fixed => "offset",
            MenuSide::Auto if layout.mode == MenuMode::Page => "inside",
            MenuSide::Auto => "overlay",
        };
        object([
            ("component", string(&menu.key.id)),
            ("binding", string(menu.binding())),
            ("mode", string(mode)),
            ("side", string(side)),
            ("parent_bounds", bounds(layout.parent)),
            ("trigger_bounds", bounds(layout.row)),
            ("bounds", bounds(layout.area)),
        ])
    }

    fn dragged_submenu(&self) -> Option<Layout> {
        let (layout, viewport) = self.workspace.submenu.as_ref()?.dragged?;
        (viewport.map(f32::to_bits) == self.viewport.map(f32::to_bits)).then_some(layout)
    }

    pub(super) fn submenu_origin(&self, origin: [f32; 2]) -> [f32; 2] {
        self.dragged_submenu()
            .map_or(origin, |child| child.constrain(self.viewport, origin))
    }

    pub(super) fn draw_submenu(&self, ui: &mut Frame) {
        let Some(menu) = &self.workspace.submenu else {
            return;
        };
        let Some((row, t)) = menu.trigger(ui) else {
            return;
        };
        if let Some(p) = menu.palette {
            if !p.current(self) {
                return;
            }
            let geometry = t.layout(
                row,
                self.viewport,
                menu.preferred,
                [320., super::picker::height(self.viewport[1]) + 20.],
            );
            let area = self.draw_child(ui, &t, geometry);
            p.picker.draw(
                ui,
                rect(area.x + 4., area.y + 10., area.w - 8., area.h - 20.),
                p.handle,
            );
        } else {
            let Some(binding) = self.binding(menu.binding()).filter(|b| b.reason.is_none()) else {
                return;
            };
            let Kind::Choice(steps) = binding.kind else {
                return;
            };
            let height = HEADER + STEP * px(steps.len().min(8)) + 6.;
            let geometry = t.layout(row, self.viewport, menu.preferred, [250., height]);
            let area = self.draw_child(ui, &t, geometry);
            ui.text(
                rect(area.x + 14., area.y + 5., area.w - 60., 34.),
                &binding.label,
                TEXT,
                BG,
            );
            ui.dismiss(
                rect(area.x + area.w - 38., area.y + 6., 30., 30.),
                Act::DismissMenu,
            );
            let count = visible_choices(area.h, steps.len());
            let start = menu.scroll.min(steps.len() - count);
            for (i, step) in steps.iter().skip(start).take(count).enumerate() {
                let button = rect(
                    area.x + 9.,
                    area.y + HEADER + px(i) * STEP,
                    area.w - 18.,
                    STEP - 3.,
                );
                let active = binding
                    .value
                    .as_f64()
                    .is_some_and(|n| (n - step.value).abs() < 1e-6);
                ui.button(
                    button,
                    &step.name,
                    Act::MenuChoice(step.value),
                    if active { MINT } else { SOFT },
                );
            }
            if steps.len() > count {
                let stride = STEP * px(count) / px(steps.len());
                ui.round(
                    rect(
                        area.x + area.w - 6.,
                        area.y + HEADER + px(start) * stride,
                        3.,
                        stride * px(count),
                    ),
                    1.,
                    MINT,
                );
            }
        }
    }

    fn draw_child(&self, ui: &mut Frame, t: &Trigger, layout: Layout) -> Rect {
        let layout = self
            .dragged_submenu()
            .map_or(layout, |previous| previous.translated(layout));
        if layout.mode == MenuMode::Page {
            if let Some(h) = t.key.owner {
                ui.inspector_rows.retain(|(id, _, _)| *id != Some(h));
            } else if t.header > 0. {
                ui.settings.retain(|widget| widget.y < layout.area.y);
            }
        }
        ui.submenu = Some(layout);
        layout.panel(ui, t.shell.clone());
        let r = layout.area;
        // The child's title strip shares the parent's drag handle. Picker
        // controls painted later take precedence over it.
        if let Some(h) = t.key.owner.filter(|h| self.single_object() == Some(*h)) {
            let action = if self.selection_pinned() {
                Action::Header
            } else {
                Action::Reposition(t.parent)
            };
            ui.hits
                .push((rect(r.x, r.y, r.w, 42.), Act::Panel(h, action)));
        }
        r
    }

    pub(super) fn choose_option(&mut self, value: f64) -> Result<(), String> {
        if let Some(menu) = self.workspace.submenu.take() {
            self.write_binding(menu.binding(), &float(value))?;
        }
        Ok(())
    }

    fn scroll_submenu(&mut self, wheel: f32) {
        let Some(menu) = &self.workspace.submenu else {
            return;
        };
        let Some(Kind::Choice(steps)) = self.binding(menu.binding()).map(|b| b.kind) else {
            return;
        };
        let Some(geometry) = self.workspace_frame().submenu else {
            return;
        };
        let limit = steps.len() - visible_choices(geometry.area.h, steps.len());
        if let Some(menu) = &mut self.workspace.submenu {
            menu.scroll = if wheel > 0. {
                menu.scroll.saturating_sub(1)
            } else {
                (menu.scroll + 1).min(limit)
            };
        }
    }

    pub(super) fn submenu_input(
        &mut self,
        input: &EditorInput,
        pressed: bool,
    ) -> Result<bool, String> {
        let Some(menu) = &self.workspace.submenu else {
            return Ok(false);
        };
        if input.keys.contains(&EditorKey::Clear) || input.buttons[1] || input.buttons[2] {
            self.dismiss_submenu()?;
        } else if menu.palette.is_some_and(|p| !p.current(self)) {
            self.dismiss_submenu()?;
            return Ok(false);
        } else if let Some((p, track)) = menu.palette.and_then(|p| p.drag.map(|t| (p, t))) {
            if self.workspace.inline != Some(p.handle) {
                self.dismiss_submenu()?;
            } else if !input.buttons[0]
                || self.live.last.map(f32::to_bits) != [input.x, input.y].map(f32::to_bits)
            {
                self.update_pick(p, track, input.x, input.y, input.buttons[0])?;
            }
        } else if pressed {
            let owner = menu.key.owner;
            let frame = self.workspace_frame();
            let Some(layout) = frame.submenu else {
                self.dismiss_submenu()?;
                return Ok(false);
            };
            let (x, y) = (input.x, input.y);
            let action = frame
                .hits
                .into_iter()
                .rev()
                .find(|(r, _)| r.contains(x, y))
                .map(|(_, a)| a);
            match action {
                Some(
                    a @ (Act::Panel(_, Action::Pick(_)) | Act::DismissMenu | Act::MenuChoice(_)),
                ) => self.activate(a, x, y)?,
                Some(Act::Panel(h, action @ (Action::Header | Action::Reposition(_))))
                    if owner == Some(h) =>
                {
                    self.activate(Act::Panel(h, action), x, y)?;
                    if let Some(open) = self.workspace.submenu.as_mut() {
                        if layout.mode != MenuMode::Floating {
                            open.dragged = Some((layout, self.viewport));
                        }
                    }
                }
                Some(Act::Panel(h, action @ (Action::Pin(_) | Action::Unpin)))
                    if owner == Some(h) && layout.mode == MenuMode::Page =>
                {
                    let page = self.workspace.submenu.take();
                    let result = self.activate(Act::Panel(h, action), x, y);
                    self.workspace.submenu = page;
                    result?;
                }
                Some(Act::Block)
                    if layout.area.contains(x, y)
                        || (layout.mode != MenuMode::Floating
                            && outline::bridge(layout.parent, layout.area)
                                .is_some_and(|r| r.contains(x, y))) => {}
                _ => self.dismiss_submenu()?,
            }
        } else if input.wheel != 0. {
            self.scroll_submenu(input.wheel);
        }
        Ok(true)
    }
}

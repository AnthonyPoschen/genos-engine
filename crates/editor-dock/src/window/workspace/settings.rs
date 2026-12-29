//! Settings shares the workspace's input, theme and text. The engine supplies
//! the choices and live values. A list replaces its parent until Back or Escape.
use super::super::custom::Binding;
use super::controls::Act;
use super::draw::{rect, Frame, BG, DARK, LINE, MINT, MUTED, SOFT, TEXT};
use super::paint::{GAP, TOP};
use super::{Editor, Rect, Surface};
use crate::debug_panel::{DebugEvent, DebugWidget, Setting, SettingList};
use crate::widgets::px;
use genos_ui::{Action, PanelBlock, PanelDropdown, PanelRow, PanelSlider};

const STEP: f32 = 39.;
const HEADER: f32 = 50.;
const FOOT: f32 = 8.;
const AA: [(&str, &str); 5] = [
    ("off", "Off"),
    ("fxaa", "FXAA"),
    ("taa2x", "TAA 2x"),
    ("taa4x", "TAA 4x"),
    ("taa8x", "TAA 8x"),
];

fn aa_label(code: &str) -> &'static str {
    match code {
        "taa" => "TAA 8x",
        "fsr" => "FSR",
        "dlaa" => "DLAA",
        _ => AA.iter().find(|(key, _)| *key == code).map_or("Unknown", |(_, name)| *name),
    }
}

struct Menu {
    title: String,
    items: Vec<Item>,
}

struct Item {
    label: String,
    id: u32,
    kind: Kind,
}

enum Kind {
    Link(Act),
    Check(bool, Act),
    Button(bool),
    Fold(bool),
    Slider(PanelSlider),
    List(PanelDropdown),
    Antialias,
    Choice(Act, bool),
    Note,
    Component(usize, Binding),
}

impl Menu {
    fn push(&mut self, label: &str, id: u32, kind: Kind) {
        self.items.push(Item {
            label: label.into(),
            id,
            kind,
        });
    }

    fn rows(&mut self, rows: &[PanelRow]) {
        for row in rows {
            let before = self.items.len();
            for button in &row.buttons {
                self.push(&button.text, button.id, Kind::Button(button.selected));
            }
            for check in &row.checks {
                let label = match (row.label.as_str(), check.text.as_str()) {
                    ("FPS", "Show") => "FPS counter",
                    ("FPS", "Lights") => "Light wireframes",
                    (_, "") => &row.label,
                    (_, text) => text,
                };
                let event = DebugEvent::Act(Action::Toggle { id: check.id, on: !check.on });
                self.push(label, check.id, Kind::Check(check.on, Act::Setting(Setting::Event(event))));
            }
            if let Some(drop) = &row.dropdown {
                self.push(&row.label, drop.id, Kind::List(drop.clone()));
            }
            if let Some(slider) = &row.slider {
                let label = if row.label == "FPS" {
                    "Update rate"
                } else {
                    &row.label
                };
                self.push(label, slider.id, Kind::Slider(slider.clone()));
            }
            if self.items.len() == before && !row.label.is_empty() {
                self.push(&row.label, 0, Kind::Note);
            }
        }
    }

    fn collect(&mut self, editor: &Editor, blocks: &[PanelBlock]) {
        for block in blocks {
            match block {
                PanelBlock::Rows(rows) => self.rows(rows),
                PanelBlock::Section(group) => {
                    let closed = editor
                        .panel
                        .folds
                        .get(&group.id)
                        .copied()
                        .unwrap_or(group.collapsed);
                    self.push(&group.title, group.id, Kind::Fold(closed));
                    if !closed {
                        self.rows(&group.rows);
                        self.collect(editor, &group.blocks);
                    }
                }
                PanelBlock::Tabs(strip) => {
                    for tab in &strip.tabs {
                        self.collect(editor, &tab.blocks);
                    }
                }
            }
        }
    }
}

fn title(name: &str) -> &str {
    match name {
        "Features" => "Rendering",
        "Perf" => "Performance",
        "Limits" => "Joint limits",
        other => other,
    }
}

impl Editor {
    /// Saved viewport preference, independent of the launch override.
    #[must_use]
    pub fn antialias(&self) -> &'static str {
        self.antialias
    }

    /// Restore the viewport preference.
    ///
    /// # Errors
    /// Returns an error if the mode is unavailable in the menu.
    pub fn set_antialias(&mut self, mode: &str) -> Result<(), String> {
        let key = if mode == "taa" { "taa8x" } else { mode };
        self.antialias = AA.into_iter().find(|(code, _)| *code == key)
            .ok_or_else(|| format!("unknown editor anti-aliasing mode {mode}"))?.0;
        Ok(())
    }

    /// Show the command-line override without changing the saved preference.
    pub fn force_antialias(&mut self, mode: Option<&'static str>) {
        self.forced_antialias = mode;
    }

    /// The Settings controls as laid out now, in window pixels, with the
    /// choices of an open list. For a click test.
    #[must_use]
    pub fn debug_widgets(&self) -> Vec<DebugWidget> {
        self.workspace_frame().settings
    }

    /// Open a registered Settings page and reset its scroll and list state.
    ///
    /// # Errors
    /// Returns an error for an absent page or a blocked workspace.
    pub fn open_settings_page(&mut self, id: u32) -> Result<(), String> {
        if self.panel.tab_title(id).is_none() {
            return Err("Unknown Settings page".into());
        }
        self.show_surface("settings")?;
        self.panel.activate(Setting::Page(id), 0.);
        Ok(())
    }

    // Without a skeleton the engine supplies just the scene-wide clamp.
    fn limits_menu(&self) -> Menu {
        let mut limits = Menu {
            title: String::new(),
            items: vec![],
        };
        if let Some(tab) = self.panel.tabs().find(|t| t.title == "Limits") {
            limits.collect(self, &tab.blocks);
        }
        limits
    }

    fn settings_menu(&self) -> Menu {
        let mut menu = Menu {
            title: "Settings".into(),
            items: Vec::new(),
        };
        if self.panel.changes {
            menu.title = "Changes".into();
            for (label, action) in [
                ("Undo", "undo"),
                ("Redo", "redo"),
                ("Undo agent change", "undo_agent"),
                (
                    if self.hold {
                        "Resume agent edits"
                    } else {
                        "Hold agent edits"
                    },
                    "hold",
                ),
            ] {
                menu.push(label, 0, Kind::Link(Act::Command(action)));
            }
        } else if let Some(tab) = self.panel.tabs().find(|t| Some(t.id) == self.panel.page) {
            menu.title = title(&tab.title).into();
            if menu.title == "Rendering" {
                if matches!(self.panel.list, Some(SettingList::Antialias)) && self.forced_antialias.is_none() {
                    menu.title = "Anti-aliasing".into();
                    for (code, name) in AA {
                        menu.push(name, 0, Kind::Choice(Act::Antialias(code), code == self.antialias));
                    }
                    return menu;
                }
                menu.push("Anti-aliasing", 0, Kind::Antialias);
            }
            menu.collect(self, &tab.blocks);
            if tab.title == "Scene" {
                let limits = self.limits_menu();
                if limits.items.len() == 1 {
                    menu.items.extend(limits.items);
                }
            }
            if let Some(SettingList::Panel(id)) = &self.panel.list {
                let id = *id;
                for item in &menu.items {
                    if let Kind::List(list) = &item.kind {
                        if id == list.id {
                            let mut choices = Menu {
                                title: item.label.clone(),
                                items: vec![],
                            };
                            let selected = list.selected_index();
                            for (i, choice) in list.choices.iter().enumerate() {
                                choices.push(
                                    &choice.name,
                                    id,
                                    Kind::Choice(Act::Setting(Setting::Event(DebugEvent::Act(
                                        Action::Select { id, value: choice.value },
                                    ))), i == selected),
                                );
                            }
                            return choices;
                        }
                    }
                }
            }
        } else {
            menu.push("Light gizmos", 0, Kind::Check(self.light_gizmos, Act::LightGizmos(!self.light_gizmos)));
            for tab in self.panel.tabs() {
                if tab.title == "Limits" && self.limits_menu().items.len() <= 1 {
                    continue;
                }
                if tab.title == "Perf" {
                    let mut page = Menu {
                        title: String::new(),
                        items: vec![],
                    };
                    page.collect(self, &tab.blocks);
                    if let Some(fps) = page
                        .items
                        .into_iter()
                        .find(|item| item.label == "FPS counter")
                    {
                        menu.items.insert(0, fps);
                    }
                }
                menu.push(
                    title(&tab.title),
                    tab.id,
                    Kind::Link(Act::Setting(Setting::Page(tab.id))),
                );
            }
            if !self.workspace.scene_ask {
                menu.push("Meshes", 0, Kind::Link(Act::Meshes));
            }
            menu.push("Changes", 0, Kind::Link(Act::Setting(Setting::Changes)));
            for (index, c) in self.custom.layout.components.iter().enumerate() {
                if self.component_visible(c) {
                    if let Some(binding) = self.binding(&c.bind).filter(|b| b.reason.is_none()) {
                        menu.items.push(Item {
                            label: c.label.as_ref().unwrap_or(&binding.label).clone(),
                            id: 0,
                            kind: Kind::Component(index, binding),
                        });
                    }
                }
            }
        }
        menu
    }

    fn settings_capacity(&self) -> usize {
        let room = self.space_below_ask("settings") - HEADER - FOOT - GAP;
        (1..=10)
            .take_while(|n| px(*n) * STEP <= room)
            .count()
            .max(1)
    }

    pub(super) fn settings_limit(&self) -> usize {
        self.settings_menu()
            .items
            .len()
            .saturating_sub(self.settings_capacity())
    }

    fn menu_rect(&self, rows: usize) -> Rect {
        let width = self.panel_width("settings");
        let height = HEADER + FOOT + px(rows.min(self.settings_capacity())) * STEP;
        let bar = self.place_panel("toolbar", rect(GAP, GAP, self.panel_width("toolbar"), 46.));
        self.beside_ask(self.place_panel("settings", rect(bar.x, bar.y + TOP - GAP, width, height)))
    }

    pub(in crate::window) fn settings_area(&self) -> Option<Rect> {
        (self.workspace.surface == Surface::Settings)
            .then(|| self.menu_rect(self.settings_menu().items.len()))
    }

    pub(super) fn draw_settings(&self, ui: &mut Frame) {
        let menu = self.settings_menu();
        let count = menu.items.len();
        let r = self.menu_rect(count);
        ui.panel(r);
        let mut left = r.x + 17.;
        if self.panel.page.is_some() || self.panel.changes {
            let back = rect(r.x + 6., r.y + 6., 32., 32.);
            if ui.hot(back) {
                ui.round(back, 6., SOFT);
            }
            arrow(ui, back.x + 16., back.y + 16., -1.);
            widget(ui, back, 0, "Back");
            ui.hits.push((back, Act::Setting(Setting::Back)));
            left = back.x + 37.;
        }
        ui.text(
            rect(left, r.y + 4., r.x + r.w - 46. - left, 36.),
            &menu.title,
            TEXT,
            BG,
        );
        ui.close(rect(r.x + r.w - 39., r.y + 6., 32., 32.));
        ui.box_at(rect(r.x + 14., r.y + 44., r.w - 28., 1.), LINE);
        let n = self.settings_capacity().min(count);
        let first = self.workspace.scroll.min(count - n);
        for (i, item) in menu.items.into_iter().skip(first).take(n).enumerate() {
            let row = rect(r.x + 7., r.y + HEADER + px(i) * STEP, r.w - 14., STEP - 2.);
            draw_item(self, ui, row, item);
        }
        if n < count {
            let h = px(n) * STEP;
            ui.round(
                rect(
                    r.x + r.w - 6.,
                    r.y + HEADER + h * px(first) / px(count),
                    3.,
                    h * px(n) / px(count),
                ),
                1.,
                MUTED,
            );
        }
    }
}

fn widget(ui: &mut Frame, r: Rect, id: u32, label: &str) {
    ui.settings.push(DebugWidget {
        id,
        text: label.into(),
        x: r.x,
        y: r.y,
        w: r.w,
        h: r.h,
    });
}

fn arrow(ui: &mut Frame, x: f32, y: f32, dir: f32) {
    for i in -4_i16..=4 {
        ui.box_at(
            rect(x - f32::from(i.abs()) * dir, y + f32::from(i), 2., 2.),
            MUTED,
        );
    }
}

fn slider_text(slider: &PanelSlider) -> String {
    if let Some(step) = slider.steps.iter().min_by(|a, b| {
        (a.value - slider.value)
            .abs()
            .total_cmp(&(b.value - slider.value).abs())
    }) {
        return step.name.clone();
    }
    if slider.text.is_empty() {
        slider.tip()
    } else {
        slider.text.clone()
    }
}

fn draw_item(editor: &Editor, ui: &mut Frame, r: Rect, item: Item) {
    let Item { kind, label, id } = item;
    let bg = if ui.hot(r) && !matches!(kind, Kind::Note) {
        SOFT
    } else {
        BG
    };
    ui.round(r, 7., bg);
    let right = r.x + r.w - 13.;
    let cy = r.y + r.h / 2.;
    let mut text = rect(r.x + 10., r.y, r.w - 52., r.h);
    let event = |action| Act::Setting(Setting::Event(DebugEvent::Act(action)));
    let action = match kind {
        Kind::Link(action) => {
            if !matches!(action, Act::Command(_)) {
                arrow(ui, right, cy, 1.);
            }
            action
        }
        Kind::Check(on, toggle) => {
            let track = rect(right - 34., cy - 10., 36., 20.);
            ui.round(track, 10., if on { MINT } else { LINE });
            ui.round(
                rect(track.x + if on { 19. } else { 3. }, cy - 7., 14., 14.),
                7.,
                if on { DARK } else { TEXT },
            );
            text.w -= 10.;
            toggle
        }
        Kind::Slider(slider) => {
            let track = rect(r.x + r.w * 0.40, r.y, r.w * 0.33, r.h);
            text.w = track.x - text.x - 8.;
            let w = slider.share() * track.w;
            ui.round(rect(track.x, cy - 2., track.w, 4.), 2., LINE);
            if w > 0. {
                ui.round(rect(track.x, cy - 2., w, 4.), 2., MINT);
            }
            ui.round(rect(track.x + w - 5., cy - 5., 10., 10.), 5., TEXT);
            let value = rect(
                track.x + track.w + 9.,
                r.y,
                r.x + r.w - track.x - track.w - 13.,
                r.h,
            );
            let readout = slider_text(&slider);
            ui.centered(value, &readout, MINT, bg);
            ui.text(text, &label, TEXT, bg);
            widget(ui, text, 0, &label);
            widget(ui, track, id, &readout);
            ui.hits
                .push((track, Act::Setting(Setting::Slider(slider, track))));
            return;
        }
        Kind::Antialias => {
            text.w = r.w * 0.43;
            let value = rect(text.x + text.w, r.y, r.w - text.w - 36., r.h);
            let (name, action) = if let Some(mode) = editor.forced_antialias {
                (format!("{} (--aa)", aa_label(mode)), Act::Block)
            } else {
                arrow(ui, right, cy, 1.);
                (aa_label(editor.antialias).to_owned(), Act::Setting(Setting::List(SettingList::Antialias)))
            };
            ui.text(value, &name, MINT, bg);
            widget(ui, value, id, &name);
            action
        }
        Kind::List(list) => {
            text.w = r.w * 0.36;
            let value = rect(text.x + text.w, r.y, r.w - text.w - 40., r.h);
            let name = list.selected_name();
            ui.text(value, &name, MINT, bg);
            widget(ui, value, id, &name);
            arrow(ui, right, cy, 1.);
            Act::Setting(Setting::List(SettingList::Panel(id)))
        }
        Kind::Fold(collapsed) => {
            ui.centered(
                rect(right - 14., r.y, 16., r.h),
                if collapsed { "+" } else { "-" },
                MUTED,
                bg,
            );
            Act::Setting(Setting::Event(DebugEvent::Fold {
                id,
                collapsed: !collapsed,
            }))
        }
        Kind::Button(on) | Kind::Choice(_, on) => {
            if on {
                ui.round(rect(right - 7., cy - 4., 8., 8.), 4., MINT);
            }
            if let Kind::Choice(action, _) = kind {
                action
            } else {
                event(Action::Press(id))
            }
        }
        Kind::Component(index, binding) => {
            widget(ui, r, id, &label);
            editor.draw_control(ui, &editor.custom.layout.components[index], r, binding);
            return;
        }
        Kind::Note => {
            ui.text(rect(text.x, text.y, r.w - 20., r.h), &label, MUTED, bg);
            return;
        }
    };
    ui.text(text, &label, TEXT, bg);
    widget(ui, r, id, &label);
    ui.hits.push((r, action));
}

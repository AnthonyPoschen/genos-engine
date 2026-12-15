//! Assemble the visible inspector from the resolved UI layer, in author order.
//! Bill indices stay in the full agent-facing description, even when rows are filtered.
use super::super::{
    custom::{Binding, Component, ComponentPanel, InspectRow},
    selection::Line,
    tools::{LightMode, Slider},
    tuning::RowAct,
    SceneHandle,
};
use super::controls::Act;
use super::draw::{rect, Frame, BG, HOT, MINT, MUTED, SOFT, TEXT};
use super::picker::Picker;
use super::pins::Action;
use super::{Editor, Rect};

enum Row {
    Detail(usize, Line),
    Mode(SceneHandle, String, LightMode),
    Color(SceneHandle, String, Picker),
    Light(SceneHandle, Slider, f64),
    Bound(SceneHandle, Component, Binding),
}

impl Row {
    fn height(&self) -> f32 {
        match self {
            Self::Detail(..) => 32.,
            Self::Mode(..) => 50.,
            Self::Color(..) | Self::Light(..) => 55.,
            Self::Bound(_, c, _) => c.height,
        }
    }

    fn label(&self) -> &str {
        match self {
            Self::Detail(_, line) => line.label.trim(),
            Self::Light(_, slider, _) => &slider.label,
            Self::Mode(_, label, _) | Self::Color(_, label, _) => label,
            Self::Bound(_, c, b) => c.label.as_ref().unwrap_or(&b.label),
        }
    }

    fn paint(self, editor: &Editor, ui: &mut Frame, r: Rect, pin: Option<SceneHandle>) {
        let point = match &self {
            Self::Detail(..) => [r.x + 12., r.y + (r.h - 1.) * 0.5],
            Self::Light(..) => [r.x + r.w * 0.5, r.y + r.h * 0.66 + 3.],
            Self::Mode(..) | Self::Color(..) | Self::Bound(..) => {
                [r.x + r.w * 0.5, r.y + r.h * 0.5]
            }
        };
        ui.inspector_rows
            .push((pin.or(editor.selection), self.label().into(), point));
        match self {
            Self::Detail(index, line) => {
                let action = pin.map_or(Act::Bill(index), |h| Act::Panel(h, Action::Bill(index)));
                draw_detail(ui, Rect { h: r.h - 1., ..r }, &line, action);
            }
            Self::Light(h, slider, step) => Editor::draw_slider(
                ui,
                &slider,
                rect(r.x + 5., r.y, r.w - 10., r.h),
                Some(h),
                step,
            ),
            Self::Mode(h, label, current) => {
                let w = (r.w * 0.32).min(92.);
                let x = r.x + r.w - 2. * w - 6.;
                ui.text(
                    rect(r.x + 5., r.y + 1., r.w - 2. * w - 15., 34.),
                    &label,
                    TEXT,
                    BG,
                );
                for (left, name, mode) in [
                    (x, "White", LightMode::White),
                    (x + w + 4., "RGB", LightMode::Rgb),
                ] {
                    let button = rect(left, r.y + 1., w, 34.);
                    ui.inspector_rows.push((
                        Some(h),
                        name.into(),
                        [left + w * 0.5, button.y + 17.],
                    ));
                    ui.button(
                        button,
                        name,
                        Act::Panel(h, Action::Mode(mode)),
                        if current == mode { MINT } else { SOFT },
                    );
                }
            }
            Self::Color(h, label, picker) => picker.button(
                ui,
                Rect { h: 42., ..r },
                &label,
                Act::Panel(h, Action::Color),
            ),
            Self::Bound(h, c, binding) => editor.draw_bound_control(ui, &c, r, binding, Some(h)),
        }
    }
}

fn draw_detail(ui: &mut Frame, b: Rect, line: &Line, action: Act) {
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
    ui.hits.push((b, action));
}

const FIXED: f32 = 101.;

pub(super) struct Inspector {
    rows: Vec<Row>,
    pub height: f32,
    pub limit: usize,
}

impl Inspector {
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    fn new(rows: Vec<Row>, available: f32) -> Self {
        let content = rows.iter().map(Row::height).sum::<f32>();
        let room = (available - FIXED - 18.).max(55.);
        let mut tail = 0.;
        let mut limit = rows.len();
        for row in rows.iter().rev() {
            if tail + row.height() > room {
                break;
            }
            tail += row.height();
            limit -= 1;
        }
        Self {
            rows,
            height: FIXED + content.min(room),
            limit,
        }
    }

    pub fn draw(
        self,
        editor: &Editor,
        ui: &mut Frame,
        card: Rect,
        pin: Option<SceneHandle>,
        start: usize,
    ) -> usize {
        let mut y = card.y + 49.;
        let mut count = 0;
        for row in self.rows.into_iter().skip(start) {
            let height = row.height();
            if y + height > card.y + card.h - 51. {
                break;
            }
            row.paint(editor, ui, rect(card.x + 10., y, card.w - 20., height), pin);
            y += height;
            count += 1;
        }
        count
    }
}

impl Editor {
    pub(super) fn inspector(&self, pin: Option<SceneHandle>) -> Inspector {
        let handle = pin.or(self.selection);
        let room = self.space_below_ask("inspect");
        let Some((h, kind)) = handle.zip(self.kind_of(handle)) else {
            // Asset navigation and standalone tuning sessions use their own rows.
            return Inspector::new(
                self.bill()
                    .into_iter()
                    .enumerate()
                    .map(|(i, line)| Row::Detail(i, line))
                    .collect(),
                room,
            );
        };
        let mut rows = Vec::new();
        if let Some(layout) = self.custom.layout.inspectors.get(kind) {
            for (index, spec) in layout.iter().enumerate() {
                if spec
                    .scene
                    .as_deref()
                    .is_some_and(|s| self.scene_name() != s)
                    || spec.mode.is_some_and(|m| m != self.light_mode(h))
                {
                    continue;
                }
                match spec.bind.as_str() {
                    "object.tuning" => {
                        // The agent bill puts the standalone light preview first.
                        let first = usize::from(kind == "light");
                        for (i, (session, line)) in self.tuning_lines().enumerate() {
                            if session.targets(h) {
                                rows.push(Row::Detail(first + i, line));
                            }
                        }
                    }
                    "object.details" | "object.links" => {
                        let bill = pin.map_or_else(|| self.bill(), |_| self.bill_for(Some(h), 1));
                        for (i, line) in bill.into_iter().enumerate() {
                            if matches!(line.act, Some(RowAct::LightSettings)) {
                                continue;
                            }
                            if spec.bind == "object.links" && line.opens.is_none() {
                                continue;
                            }
                            rows.push(Row::Detail(i, line));
                        }
                    }
                    _ => rows.extend(self.inspector_control(h, index, spec)),
                }
            }
        }
        Inspector::new(rows, room)
    }

    fn inspector_control(&self, h: SceneHandle, index: usize, spec: &InspectRow) -> Option<Row> {
        if spec.bind == "light.mode" {
            return Some(Row::Mode(
                h,
                spec.label.clone().unwrap_or_else(|| "Mode".into()),
                self.light_mode(h),
            ));
        }
        if let Some(field) = spec.bind.strip_prefix("light.") {
            let range = spec.range?;
            let mut slider = self
                .inspector_light(h)
                .sliders
                .into_iter()
                .find(|s| s.field == field)?;
            slider.min = range.min;
            slider.max = range.max;
            if let Some(label) = &spec.label {
                slider.label.clone_from(label);
            }
            return Some(Row::Light(h, slider, range.step));
        }
        if spec.widget == "color" {
            let picker = self.light_picker(h)?;
            return Some(Row::Color(
                h,
                spec.label.clone().unwrap_or_else(|| "Color".into()),
                picker,
            ));
        }
        let binding = self.binding_for(&spec.bind, Some(h))?;
        if binding.reason.is_some() && binding.value.is_null() && spec.widget != "button" {
            return None;
        }
        let c = Component {
            id: format!("inspect:{}:{}:{index}", h.index(), h.generation()),
            bind: spec.bind.clone(),
            label: spec.label.clone(),
            widget: spec.widget.clone(),
            panel: ComponentPanel::default(),
            height: if spec.range.is_some() { 52. } else { 38. },
            accent: None,
            visible: true,
            settings: true,
            scene: spec.scene.clone(),
            kind: None,
            range: spec.range,
        };
        Some(Row::Bound(h, c, binding))
    }
}

//! The Debug leaf: the lighting program's settings as dock controls.
//!
//! The rows come from the program as [`genos_ui::PanelBlock`] values: tabs,
//! folds, and rows of a label with buttons, check boxes, a dropdown, or a
//! slider. This draws them with the dock's own widgets and reports a press as
//! a [`DebugEvent`]. It holds only what a person changes while looking: the
//! page, the folds, the scroll, an open list, and a held slider. The value of
//! every control is the program's, set each frame by [`DebugPanel::set_model`].
//!
//! A tab strip that is wider than the leaf scrolls by whole tabs: a label
//! stays on one line and is never cut. The wheel scrolls the page.

use std::collections::BTreeMap;

use genos_ui::{Action, Paint, PanelBlock, PanelDropdown, PanelRow, PanelSlider, PanelTabs, Rect};

use crate::widgets::{
    self, clip_to, fill, outline, px, text, text_in, text_width, ADVANCE, BUTTON, DIM, EDGE, FIELD,
    GLYPH_H, HOT, SELECT, TEXT, TITLE,
};

const ROW_H: f32 = 24.0;
const GAP: f32 = 6.0;
/// Space between two control columns, so a readout does not run into the next label.
const COL_GAP: f32 = 32.0;
const PAD: f32 = 8.0;
const STRIP_H: f32 = 26.0;
/// A row's cell, label and control. A wide leaf fits several side by side.
const CELL_W: f32 = 560.0;
const LABEL_W: f32 = 256.0;
/// Room left for a control after its label.
const CONTROL_MIN: f32 = 80.0;
const ARROW_W: f32 = 22.0;
const BAR_W: f32 = 8.0;
const LIST_ROWS: usize = 10;
const LIST_W_MAX: f32 = 360.0;
const DROP_MAX: f32 = 260.0;
const READOUT_MAX: f32 = 150.0;
const SCROLL_STEP: f32 = ROW_H * 2.0;
/// A dropdown box's room for its caret and its margins.
const DROP_TEXT_PAD: f32 = 26.0;

/// What a control reported.
#[derive(Clone, Debug, PartialEq)]
pub enum DebugEvent {
    /// A slider moved, a choice was picked, a box was ticked, or a button was
    /// pressed. The ids are the program's.
    Act(Action),
    /// The page `id` was opened.
    Tab(u32),
    /// The fold `id` was closed or opened.
    Fold { id: u32, collapsed: bool },
}

/// One control as laid out last, in window pixels. A click test finds a
/// control by its words and presses its centre.
#[derive(Clone, Debug, PartialEq)]
pub struct DebugWidget {
    pub id: u32,
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl DebugWidget {
    /// The centre of the control, in window pixels.
    #[must_use]
    pub fn centre(&self) -> [f32; 2] {
        [self.x + self.w * 0.5, self.y + self.h * 0.5]
    }
}

/// The pointer for one frame, in window pixels.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Pointer {
    pub(crate) x: f32,
    pub(crate) y: f32,
    /// The left button went down this frame.
    pub(crate) pressed: bool,
    pub(crate) held: bool,
    /// Wheel notches, positive away from the person.
    pub(crate) wheel: f32,
}

enum Kind {
    Label { text: String, bright: bool },
    Tab { strip: u32, id: u32, text: String, on: bool },
    Arrow { strip: u32, forward: bool, enabled: bool },
    Fold { id: u32, title: String, collapsed: bool },
    Button { id: u32, text: String, on: bool },
    Check { id: u32, text: String, on: bool },
    Slider { slider: PanelSlider, track: Rect, readout: String },
    Drop { dropdown: PanelDropdown },
}

struct Cell {
    rect: Rect,
    kind: Kind,
    /// The words a hover shows: a cut label in full, or a slider's exact value.
    tip: Option<String>,
}

impl Cell {
    fn new(rect: Rect, kind: Kind) -> Self {
        Self { rect, kind, tip: None }
    }

    fn id(&self) -> u32 {
        match &self.kind {
            Kind::Label { .. } => 0,
            Kind::Tab { id, .. }
            | Kind::Fold { id, .. }
            | Kind::Button { id, .. }
            | Kind::Check { id, .. } => *id,
            Kind::Arrow { strip, .. } => *strip,
            Kind::Slider { slider, .. } => slider.id,
            Kind::Drop { dropdown } => dropdown.id,
        }
    }

    fn words(&self) -> String {
        match &self.kind {
            Kind::Label { text, .. }
            | Kind::Tab { text, .. }
            | Kind::Button { text, .. }
            | Kind::Check { text, .. } => text.clone(),
            Kind::Fold { title, .. } => title.clone(),
            Kind::Arrow { forward, .. } => if *forward { ">" } else { "<" }.to_string(),
            Kind::Slider { readout, .. } => readout.clone(),
            Kind::Drop { dropdown } => dropdown.selected_name(),
        }
    }
}

/// Where the next control goes: cells side by side, then a new line.
struct Flow {
    x: f32,
    w: f32,
    cols: usize,
    cell_w: f32,
    y: f32,
    col: usize,
    inline: f32,
}

impl Flow {
    fn new(area: Rect) -> Self {
        let w = (area.w - PAD * 2.0).max(0.0);
        let mut cols = 1_usize;
        while cols < 8 && px(cols + 1) * (CELL_W + COL_GAP) - COL_GAP <= w {
            cols += 1;
        }
        Self {
            x: area.x + PAD,
            w,
            cols,
            cell_w: ((w - COL_GAP * (px(cols) - 1.0)) / px(cols)).max(0.0).floor(),
            y: area.y + PAD,
            col: 0,
            inline: 0.0,
        }
    }

    fn open_line(&self) -> bool {
        self.col > 0 || self.inline > 0.0
    }

    fn break_line(&mut self) {
        if self.open_line() {
            self.y += ROW_H + GAP;
            self.col = 0;
            self.inline = 0.0;
        }
    }

    fn full(&mut self) -> Rect {
        self.break_line();
        let rect = Rect { x: self.x, y: self.y, w: self.w, h: ROW_H };
        self.y += ROW_H + GAP;
        rect
    }

    fn cell(&mut self) -> Rect {
        if self.inline > 0.0 {
            self.break_line();
        }
        let x = self.x + px(self.col) * (self.cell_w + COL_GAP);
        let rect = Rect { x, y: self.y, w: self.cell_w, h: ROW_H };
        self.col += 1;
        if self.col >= self.cols {
            self.break_line();
        }
        rect
    }

    fn inline(&mut self, w: f32) -> Rect {
        if self.col > 0 {
            self.break_line();
        }
        if self.inline > 0.0 && self.inline + w > self.w {
            self.break_line();
        }
        let rect = Rect { x: self.x + self.inline, y: self.y, w, h: ROW_H };
        self.inline += w + GAP * 2.0;
        rect
    }

    fn height(&self) -> f32 {
        self.y + if self.open_line() { ROW_H + GAP } else { 0.0 }
    }
}

struct Laid {
    header: Vec<Cell>,
    header_rect: Rect,
    body: Vec<Cell>,
    body_rect: Rect,
    content_h: f32,
    scroll: f32,
    first_tab: usize,
}

struct OpenList {
    id: u32,
    first: usize,
}

/// The Debug leaf's state.
#[derive(Default)]
pub struct DebugPanel {
    blocks: Vec<PanelBlock>,
    tabs: BTreeMap<u32, u32>,
    folds: BTreeMap<u32, bool>,
    scroll: f32,
    first_tab: usize,
    open: Option<OpenList>,
    slide: Option<u32>,
    pointer: [f32; 2],
    events: Vec<DebugEvent>,
}

impl DebugPanel {
    /// The rows to show now. `tab` and `folds` are set when the program wants
    /// a page or the folds changed from outside (the first model, an agent).
    pub(crate) fn set_model(
        &mut self,
        blocks: Vec<PanelBlock>,
        tab: Option<u32>,
        folds: Option<Vec<(u32, bool)>>,
    ) {
        self.blocks = blocks;
        if let Some(id) = tab {
            let strip = self
                .strips()
                .find(|strip| strip.tabs.iter().any(|t| t.id == id))
                .map(|strip| strip.id);
            if let Some(strip) = strip {
                self.tabs.insert(strip, id);
            }
        }
        for (id, collapsed) in folds.into_iter().flatten() {
            self.folds.insert(id, collapsed);
        }
    }

    /// Where the pointer is, for hover.
    pub(crate) fn hover(&mut self, x: f32, y: f32) {
        self.pointer = [x, y];
    }

    pub(crate) fn take_events(&mut self) -> Vec<DebugEvent> {
        std::mem::take(&mut self.events)
    }

    /// The title of tab `id`, if that tab is in the leaf.
    pub(crate) fn tab_title(&self, id: u32) -> Option<String> {
        self.strips()
            .flat_map(|strip| strip.tabs.iter())
            .find(|tab| tab.id == id)
            .map(|tab| tab.title.clone())
    }

    /// Open the next page of the header strip. Returns the new tab id.
    pub(crate) fn next_tab(&mut self) -> Option<u32> {
        let (strip, ids, current) = {
            let strip = self.header_strip()?;
            let ids: Vec<u32> = strip.tabs.iter().map(|tab| tab.id).collect();
            if ids.is_empty() {
                return None;
            }
            (strip.id, ids, self.selected(strip))
        };
        let at = ids.iter().position(|id| *id == current).unwrap_or(0);
        let next = ids[(at + 1) % ids.len()];
        self.tabs.insert(strip, next);
        self.scroll = 0.0;
        self.events.push(DebugEvent::Tab(next));
        Some(next)
    }

    /// True when the pointer at `(x, y)` is the panel's: over the leaf, with
    /// a list open (it takes every press), or holding a slider (which keeps
    /// the pointer wherever it goes).
    pub(crate) fn wants(&self, x: f32, y: f32, area: Rect) -> bool {
        self.slide.is_some() || self.open.is_some() || area.contains(x, y)
    }

    fn strips(&self) -> impl Iterator<Item = &PanelTabs> {
        fn walk<'a>(blocks: &'a [PanelBlock], out: &mut Vec<&'a PanelTabs>) {
            for block in blocks {
                match block {
                    PanelBlock::Tabs(tabs) => {
                        out.push(tabs);
                        for tab in &tabs.tabs {
                            walk(&tab.blocks, out);
                        }
                    }
                    PanelBlock::Section(section) => walk(&section.blocks, out),
                    PanelBlock::Rows(_) => {}
                }
            }
        }
        let mut out = Vec::new();
        walk(&self.blocks, &mut out);
        out.into_iter()
    }

    fn header_strip(&self) -> Option<&PanelTabs> {
        self.blocks.iter().find_map(|block| match block {
            PanelBlock::Tabs(tabs) => Some(tabs),
            PanelBlock::Section(_) | PanelBlock::Rows(_) => None,
        })
    }

    fn selected(&self, strip: &PanelTabs) -> u32 {
        self.tabs
            .get(&strip.id)
            .copied()
            .filter(|id| strip.tabs.iter().any(|tab| tab.id == *id))
            .or_else(|| strip.tabs.first().map(|tab| tab.id))
            .unwrap_or(0)
    }

    fn collapsed(&self, id: u32, first: bool) -> bool {
        self.folds.get(&id).copied().unwrap_or(first)
    }

    fn layout(&self, area: Rect) -> Laid {
        let header_rect = Rect { x: area.x, y: area.y, w: area.w, h: STRIP_H };
        let mut header = Vec::new();
        let mut first_tab = self.first_tab;
        let shown = self.header_strip();
        let top = shown.map(|strip| strip.id);
        if let Some(strip) = shown {
            first_tab = self.strip_cells(strip, header_rect, first_tab, &mut header);
        }
        let body_top = if shown.is_some() { area.y + STRIP_H + GAP } else { area.y };
        let body_rect = Rect {
            x: area.x,
            y: body_top,
            w: area.w,
            h: (area.y + area.h - body_top).max(0.0),
        };
        let mut flow = Flow::new(Rect { w: body_rect.w - BAR_W, ..body_rect });
        let mut body = Vec::new();
        self.blocks_cells(&self.blocks, top, &mut flow, &mut body);
        let content_h = flow.height() - body_rect.y;
        let scroll = self.scroll.clamp(0.0, (content_h - body_rect.h).max(0.0));
        for cell in &mut body {
            cell.rect.y -= scroll;
            if let Kind::Slider { track, .. } = &mut cell.kind {
                track.y -= scroll;
            }
        }
        Laid { header, header_rect, body, body_rect, content_h, scroll, first_tab }
    }

    /// The tab cells of `strip` in `rect`. Returns the first tab shown.
    fn strip_cells(&self, strip: &PanelTabs, rect: Rect, first: usize, out: &mut Vec<Cell>) -> usize {
        let selected = self.selected(strip);
        let widths: Vec<f32> = strip.tabs.iter().map(|tab| text_width(&tab.title) + 20.0).collect();
        let total: f32 = widths.iter().map(|w| w + GAP).sum();
        let wide = total - GAP > rect.w - PAD * 2.0;
        let (left, right) = if wide {
            (rect.x + PAD + ARROW_W + GAP, rect.x + rect.w - PAD - ARROW_W - GAP)
        } else {
            (rect.x + PAD, rect.x + rect.w - PAD)
        };
        let fits = |from: usize, to: usize| -> bool {
            widths[from..=to].iter().map(|w| w + GAP).sum::<f32>() - GAP <= right - left
        };
        let count = strip.tabs.len();
        let at = strip.tabs.iter().position(|tab| tab.id == selected).unwrap_or(0);
        let mut first = first.min(count.saturating_sub(1));
        if at < first {
            first = at;
        }
        while first < at && !fits(first, at) {
            first += 1;
        }
        let mut x = left;
        let mut last = first;
        for (index, tab) in strip.tabs.iter().enumerate().skip(first) {
            let w = widths[index];
            if x + w > right + 0.5 {
                break;
            }
            let rect = Rect { x, y: rect.y + 1.0, w, h: rect.h - 2.0 };
            out.push(Cell::new(
                rect,
                Kind::Tab { strip: strip.id, id: tab.id, text: tab.title.clone(), on: tab.id == selected },
            ));
            last = index;
            x += w + GAP;
        }
        if wide {
            let bar = |x| Rect { x, y: rect.y + 1.0, w: ARROW_W, h: rect.h - 2.0 };
            out.push(Cell::new(
                bar(rect.x + PAD),
                Kind::Arrow { strip: strip.id, forward: false, enabled: first > 0 },
            ));
            out.push(Cell::new(
                bar(rect.x + rect.w - PAD - ARROW_W),
                Kind::Arrow { strip: strip.id, forward: true, enabled: last + 1 < count },
            ));
        }
        first
    }

    fn blocks_cells(&self, blocks: &[PanelBlock], top: Option<u32>, flow: &mut Flow, out: &mut Vec<Cell>) {
        for block in blocks {
            match block {
                PanelBlock::Rows(rows) => {
                    for row in rows {
                        Self::row_cells(row, flow, out);
                    }
                }
                PanelBlock::Section(section) => {
                    flow.y += if flow.y > PAD { GAP } else { 0.0 };
                    let collapsed = self.collapsed(section.id, section.collapsed);
                    let rect = flow.full();
                    out.push(Cell::new(
                        rect,
                        Kind::Fold { id: section.id, title: section.title.clone(), collapsed },
                    ));
                    if !collapsed {
                        for row in &section.rows {
                            Self::row_cells(row, flow, out);
                        }
                        self.blocks_cells(&section.blocks, top, flow, out);
                    }
                }
                PanelBlock::Tabs(strip) => {
                    let selected = self.selected(strip);
                    if Some(strip.id) != top {
                        let rect = flow.full();
                        let mut x = rect.x;
                        for tab in &strip.tabs {
                            let w = text_width(&tab.title) + 20.0;
                            out.push(Cell::new(
                                Rect { x, y: rect.y, w, h: rect.h },
                                Kind::Tab {
                                    strip: strip.id,
                                    id: tab.id,
                                    text: tab.title.clone(),
                                    on: tab.id == selected,
                                },
                            ));
                            x += w + GAP;
                        }
                    }
                    if let Some(tab) = strip.tabs.iter().find(|tab| tab.id == selected) {
                        self.blocks_cells(&tab.blocks, top, flow, out);
                    }
                }
            }
        }
    }

    fn row_cells(row: &PanelRow, flow: &mut Flow, out: &mut Vec<Cell>) {
        let controls = row.slider.is_some()
            || row.dropdown.is_some()
            || !row.buttons.is_empty()
            || !row.checks.is_empty();
        if !controls {
            let rect = flow.full();
            out.push(label_cell(rect, &row.label, true));
            return;
        }
        if row.label.is_empty() && row.slider.is_none() && row.dropdown.is_none() && row.buttons.is_empty() {
            for check in &row.checks {
                let rect = flow.inline(widgets::toggle_width(&check.text).min(flow.w));
                out.push(check_cell(rect, check.id, &check.text, check.on));
            }
            return;
        }
        let cell = flow.cell();
        let label_w = if row.label.is_empty() {
            0.0
        } else {
            LABEL_W.min((cell.w - CONTROL_MIN).max(0.0))
        };
        if label_w > 0.0 {
            out.push(label_cell(Rect { w: label_w, ..cell }, &row.label, false));
        }
        let right = cell.x + cell.w;
        let mut x = cell.x + label_w + if label_w > 0.0 { GAP } else { 0.0 };
        for button in &row.buttons {
            let w = (text_width(&button.text) + 16.0).min((right - x).max(0.0));
            let mut made = Cell::new(
                Rect { x, y: cell.y, w, h: ROW_H },
                Kind::Button { id: button.id, text: button.text.clone(), on: button.selected },
            );
            made.tip = clipped(&button.text, w - 8.0);
            out.push(made);
            x += w + GAP;
        }
        for check in &row.checks {
            let w = widgets::toggle_width(&check.text).min((right - x).max(0.0));
            out.push(check_cell(Rect { x, y: cell.y, w, h: ROW_H }, check.id, &check.text, check.on));
            x += w + GAP * 2.0;
        }
        if let Some(dropdown) = &row.dropdown {
            let w = (right - x).clamp(0.0, DROP_MAX);
            let mut made = Cell::new(
                Rect { x, y: cell.y, w, h: ROW_H },
                Kind::Drop { dropdown: dropdown.clone() },
            );
            made.tip = clipped(&dropdown.selected_name(), w - DROP_TEXT_PAD);
            out.push(made);
            x += w + GAP;
        }
        if let Some(slider) = &row.slider {
            let w = right - x;
            if w >= 60.0 {
                out.push(slider_cell(Rect { x, y: cell.y, w, h: ROW_H }, slider));
            }
        }
    }
}

fn clipped(text: &str, room: f32) -> Option<String> {
    (text_width(text) > room).then(|| text.to_string())
}

fn label_cell(rect: Rect, text: &str, bright: bool) -> Cell {
    let mut cell = Cell::new(rect, Kind::Label { text: text.to_string(), bright });
    cell.tip = clipped(text, rect.w - 4.0);
    cell
}

fn check_cell(rect: Rect, id: u32, text: &str, on: bool) -> Cell {
    let mut cell = Cell::new(rect, Kind::Check { id, text: text.to_string(), on });
    cell.tip = clipped(text, rect.w - 20.0);
    cell
}

/// The words beside a slider: the step it is on, or its number.
fn readout(slider: &PanelSlider) -> String {
    if slider.steps.is_empty() {
        return if slider.text.is_empty() { slider.tip() } else { slider.text.clone() };
    }
    slider
        .steps
        .iter()
        .min_by(|a, b| (a.value - slider.value).abs().total_cmp(&(b.value - slider.value).abs()))
        .map_or_else(String::new, |step| step.name.clone())
}

fn slider_cell(rect: Rect, slider: &PanelSlider) -> Cell {
    let readout = readout(slider);
    let readout_w = text_width(&readout).min(READOUT_MAX);
    let track = Rect { w: (rect.w - readout_w - GAP).max(0.0), ..rect };
    let mut cell = Cell::new(rect, Kind::Slider { slider: slider.clone(), track, readout });
    cell.tip = Some(slider.tip());
    cell
}

fn overlaps(a: Rect, b: Rect) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}

fn list_rows(dropdown: &PanelDropdown) -> usize {
    dropdown.choices.len().min(LIST_ROWS)
}

/// The open list under a dropdown's box, or over it when the window ends first.
fn list_rect(cell: Rect, dropdown: &PanelDropdown, bounds: [f32; 2]) -> Rect {
    let longest = dropdown.choices.iter().map(|c| text_width(&c.name)).fold(0.0, f32::max);
    let w = (longest + 16.0).clamp(cell.w, LIST_W_MAX.max(cell.w));
    let h = px(list_rows(dropdown)) * ROW_H + 2.0;
    let below = cell.y + cell.h + 1.0;
    let y = if below + h <= bounds[1] { below } else { (cell.y - h - 1.0).max(0.0) };
    Rect { x: cell.x.clamp(0.0, (bounds[0] - w).max(0.0)), y, w, h }
}

fn list_item(list: Rect, row: usize) -> Rect {
    Rect { x: list.x + 1.0, y: list.y + 1.0 + px(row) * ROW_H, w: list.w - 2.0, h: ROW_H }
}

impl Laid {
    /// The slider or dropdown with this id.
    fn control(&self, id: u32) -> Option<&Cell> {
        self.body
            .iter()
            .find(|cell| matches!(cell.kind, Kind::Slider { .. } | Kind::Drop { .. }) && cell.id() == id)
    }

    fn hit(&self, x: f32, y: f32) -> Option<&Cell> {
        let (cells, region) = if self.header_rect.contains(x, y) {
            (&self.header, self.header_rect)
        } else {
            (&self.body, self.body_rect)
        };
        if !region.contains(x, y) {
            return None;
        }
        cells.iter().rev().find(|cell| cell.rect.contains(x, y))
    }
}

impl DebugPanel {
    /// One frame of pointer over the leaf `area`. `bounds` is the window.
    pub(crate) fn input(&mut self, area: Rect, bounds: [f32; 2], p: Pointer) {
        self.pointer = [p.x, p.y];
        let laid = self.layout(area);
        self.scroll = laid.scroll;
        self.first_tab = laid.first_tab;
        if let Some(open) = self.open.take() {
            self.list_input(&laid, open, bounds, p);
            return;
        }
        if let Some(id) = self.slide {
            let held = p.held;
            self.slide = held.then_some(id);
            if let Some(Kind::Slider { slider, track, .. }) = laid.control(id).map(|cell| &cell.kind) {
                if held {
                    self.slide_to(slider, *track, p.x);
                }
            }
            return;
        }
        if !area.contains(p.x, p.y) {
            return;
        }
        if p.wheel != 0.0 {
            if laid.header_rect.contains(p.x, p.y) {
                self.first_tab = if p.wheel < 0.0 {
                    laid.first_tab + 1
                } else {
                    laid.first_tab.saturating_sub(1)
                };
            } else {
                let most = (laid.content_h - laid.body_rect.h).max(0.0);
                self.scroll = (self.scroll - p.wheel * SCROLL_STEP).clamp(0.0, most);
            }
        }
        if p.pressed {
            if let Some(cell) = laid.hit(p.x, p.y) {
                self.press(cell, &laid, p);
            }
        }
    }

    fn press(&mut self, cell: &Cell, laid: &Laid, p: Pointer) {
        match &cell.kind {
            Kind::Label { .. } => {}
            Kind::Tab { strip, id, .. } => {
                self.tabs.insert(*strip, *id);
                self.scroll = 0.0;
                self.events.push(DebugEvent::Tab(*id));
            }
            Kind::Arrow { forward, enabled, .. } => {
                if *enabled {
                    self.first_tab = if *forward {
                        laid.first_tab + 1
                    } else {
                        laid.first_tab.saturating_sub(1)
                    };
                }
            }
            Kind::Fold { id, collapsed, .. } => {
                self.folds.insert(*id, !*collapsed);
                self.events.push(DebugEvent::Fold { id: *id, collapsed: !*collapsed });
            }
            Kind::Button { id, .. } => self.events.push(DebugEvent::Act(Action::Press(*id))),
            Kind::Check { id, on, .. } => {
                self.events.push(DebugEvent::Act(Action::Toggle { id: *id, on: !*on }));
            }
            Kind::Slider { slider, track, .. } => {
                if track.contains(p.x, p.y) {
                    self.slide = Some(slider.id);
                    self.slide_to(slider, *track, p.x);
                }
            }
            Kind::Drop { dropdown } => {
                let rows = list_rows(dropdown);
                let first = dropdown
                    .selected_index()
                    .saturating_sub(rows / 2)
                    .min(dropdown.choices.len().saturating_sub(rows));
                self.open = Some(OpenList { id: dropdown.id, first });
            }
        }
    }

    fn slide_to(&mut self, slider: &PanelSlider, track: Rect, x: f32) {
        let value = slider.value_at_fraction(f64::from(widgets::share_at(track, x)));
        if (value - slider.value).abs() > f64::EPSILON {
            self.events.push(DebugEvent::Act(Action::Slide { id: slider.id, value }));
        }
    }

    fn list_input(&mut self, laid: &Laid, mut open: OpenList, bounds: [f32; 2], p: Pointer) {
        let Some(cell) = laid.control(open.id) else {
            return;
        };
        let Kind::Drop { dropdown } = &cell.kind else {
            return;
        };
        let rows = list_rows(dropdown);
        let list = list_rect(cell.rect, dropdown, bounds);
        let most = dropdown.choices.len().saturating_sub(rows);
        if p.wheel != 0.0 && list.contains(p.x, p.y) {
            open.first = if p.wheel > 0.0 { open.first.saturating_sub(1) } else { (open.first + 1).min(most) };
        }
        if p.pressed {
            let picked = (0..rows)
                .find(|row| list_item(list, *row).contains(p.x, p.y))
                .and_then(|row| dropdown.choices.get(open.first + row));
            if let Some(choice) = picked {
                self.events.push(DebugEvent::Act(Action::Select { id: dropdown.id, value: choice.value }));
            }
            return;
        }
        self.open = Some(open);
    }

    /// Paint the leaf `area` into `base`, and what floats over the dock (an
    /// open list, a hover tip) into `over`. `bounds` is the window.
    pub(crate) fn paint(&mut self, area: Rect, bounds: [f32; 2], base: &mut Vec<Paint>, over: &mut Vec<Paint>) {
        let laid = self.layout(area);
        self.scroll = laid.scroll;
        self.first_tab = laid.first_tab;
        let [x, y] = self.pointer;
        let quiet = self.open.is_none();
        let mut head = Vec::new();
        for cell in &laid.header {
            self.paint_cell(cell, quiet && cell.rect.contains(x, y) && laid.header_rect.contains(x, y), &mut head);
        }
        base.extend(clip_to(head, laid.header_rect));
        let mut body = Vec::new();
        for cell in laid.body.iter().filter(|cell| overlaps(cell.rect, laid.body_rect)) {
            self.paint_cell(cell, quiet && cell.rect.contains(x, y) && laid.body_rect.contains(x, y), &mut body);
        }
        base.extend(clip_to(body, laid.body_rect));
        if laid.content_h > laid.body_rect.h {
            let track = Rect {
                x: laid.body_rect.x + laid.body_rect.w - BAR_W,
                y: laid.body_rect.y,
                w: BAR_W,
                h: laid.body_rect.h,
            };
            fill(base, track, FIELD);
            let share = laid.body_rect.h / laid.content_h;
            let thumb_h = (track.h * share).clamp(16.0_f32.min(track.h), track.h);
            let most = (laid.content_h - laid.body_rect.h).max(1.0);
            let top = track.y + (track.h - thumb_h) * (laid.scroll / most);
            fill(base, Rect { y: top, h: thumb_h, ..track }, BUTTON);
        }
        if let Some(open) = &self.open {
            self.paint_list(&laid, open, bounds, over);
        } else if let Some(tip) = laid.hit(x, y).and_then(|cell| cell.tip.as_deref()) {
            paint_tip(tip, [x, y], bounds, over);
        }
    }

    fn paint_cell(&self, cell: &Cell, hot: bool, out: &mut Vec<Paint>) {
        let rect = cell.rect;
        match &cell.kind {
            Kind::Label { text, bright } => {
                text_in(out, text, rect, 2.0, if *bright { TEXT } else { DIM });
            }
            Kind::Tab { text, on, .. } => {
                fill(out, rect, if *on { SELECT } else if hot { HOT } else { BUTTON });
                text_in(out, text, rect, 10.0, TEXT);
            }
            Kind::Arrow { forward, enabled, .. } => {
                fill(out, rect, if hot && *enabled { HOT } else { BUTTON });
                let glyph = if *forward { ">" } else { "<" };
                text_in(out, glyph, rect, ((rect.w - ADVANCE) * 0.5).floor(), if *enabled { TEXT } else { DIM });
            }
            Kind::Fold { title, collapsed, .. } => {
                fill(out, rect, if hot { HOT } else { TITLE });
                text_in(out, if *collapsed { ">" } else { "v" }, rect, 6.0, DIM);
                text_in(out, title, rect, ADVANCE + 12.0, TEXT);
            }
            Kind::Button { text, on, .. } => widgets::button(out, rect, text, *on, hot),
            Kind::Check { text, on, .. } => widgets::toggle(out, rect, text, *on, hot),
            Kind::Slider { slider, track, readout } => {
                let count = slider.steps.len();
                let notches: Vec<f32> = if count > 1 {
                    (0..count).map(|i| px(i) / px(count - 1)).collect()
                } else {
                    Vec::new()
                };
                let held = self.slide == Some(slider.id);
                widgets::slider(out, *track, slider.share(), &notches, hot || held);
                let at = track.x + track.w + GAP;
                text_in(out, readout, Rect { x: at, ..rect }, 0.0, TEXT);
            }
            Kind::Drop { dropdown } => {
                let open = self.open.as_ref().is_some_and(|open| open.id == dropdown.id);
                widgets::dropdown(out, rect, &dropdown.selected_name(), open, hot);
            }
        }
    }

    fn paint_list(&self, laid: &Laid, open: &OpenList, bounds: [f32; 2], out: &mut Vec<Paint>) {
        let Some(cell) = laid.control(open.id) else {
            return;
        };
        let Kind::Drop { dropdown } = &cell.kind else {
            return;
        };
        let list = list_rect(cell.rect, dropdown, bounds);
        fill(out, list, FIELD);
        outline(out, list, EDGE);
        let [x, y] = self.pointer;
        let chosen = dropdown.selected_index();
        for row in 0..list_rows(dropdown) {
            let at = open.first + row;
            let Some(choice) = dropdown.choices.get(at) else {
                break;
            };
            let item = list_item(list, row);
            if at == chosen {
                fill(out, item, SELECT);
            } else if item.contains(x, y) {
                fill(out, item, HOT);
            }
            text_in(out, &choice.name, item, 6.0, TEXT);
        }
    }

    /// The controls on show, for a click test: every cell, and the choices of
    /// an open list.
    pub(crate) fn widgets(&self, area: Rect, bounds: [f32; 2]) -> Vec<DebugWidget> {
        let laid = self.layout(area);
        let widget = |id, text: String, rect: Rect| DebugWidget { id, text, x: rect.x, y: rect.y, w: rect.w, h: rect.h };
        let mut out: Vec<DebugWidget> = laid
            .header
            .iter()
            .filter(|cell| overlaps(cell.rect, laid.header_rect))
            .chain(laid.body.iter().filter(|cell| overlaps(cell.rect, laid.body_rect)))
            .map(|cell| widget(cell.id(), cell.words(), cell.rect))
            .collect();
        if let Some(open) = &self.open {
            if let Some(Kind::Drop { dropdown }) = laid.control(open.id).map(|cell| &cell.kind) {
                if let Some(cell) = laid.control(open.id) {
                    let list = list_rect(cell.rect, dropdown, bounds);
                    for row in 0..list_rows(dropdown) {
                        if let Some(choice) = dropdown.choices.get(open.first + row) {
                            out.push(widget(dropdown.id, choice.name.clone(), list_item(list, row)));
                        }
                    }
                }
            }
        }
        out
    }
}

fn paint_tip(tip: &str, at: [f32; 2], bounds: [f32; 2], out: &mut Vec<Paint>) {
    let w = text_width(tip) + 12.0;
    let h = GLYPH_H + 8.0;
    let x = (at[0] + 14.0).clamp(0.0, (bounds[0] - w).max(0.0));
    let y = if at[1] + 18.0 + h <= bounds[1] { at[1] + 18.0 } else { (at[1] - h - 6.0).max(0.0) };
    let plate = Rect { x, y, w, h };
    fill(out, plate, FIELD);
    outline(out, plate, EDGE);
    text(out, tip, x + 6.0, y + 4.0, TEXT, w - 6.0);
}

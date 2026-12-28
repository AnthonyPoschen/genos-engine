//! Live controls for the editor's floating Settings menu. The host owns the
//! values. Selecting a page, opening a list and dragging stay local to the UI.

use genos_ui::{Action, PanelBlock, PanelSlider, PanelTab, Rect};
use std::collections::BTreeMap;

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

#[derive(Debug)]
pub(crate) enum SettingList {
    Panel(u32),
    Antialias,
}

#[derive(Debug)]
pub(crate) enum Setting {
    Back,
    Page(u32),
    Changes,
    List(SettingList),
    Event(DebugEvent),
    Slider(PanelSlider, Rect),
}

#[derive(Default)]
pub(crate) struct DebugPanel {
    blocks: Vec<PanelBlock>,
    selected: Option<u32>,
    pub(crate) folds: BTreeMap<u32, bool>,
    pub(crate) page: Option<u32>,
    pub(crate) changes: bool,
    pub(crate) list: Option<SettingList>,
    slide: Option<(PanelSlider, Rect)>,
    events: Vec<DebugEvent>,
}

impl DebugPanel {
    pub(crate) fn set_model(
        &mut self,
        blocks: Vec<PanelBlock>,
        tab: Option<u32>,
        folds: Option<Vec<(u32, bool)>>,
    ) {
        self.blocks = blocks;
        if let Some(id) = tab.filter(|id| self.tab_title(*id).is_some()) {
            self.selected = Some(id);
            if self.page.is_some() && self.page != Some(id) {
                self.home();
                self.page = Some(id);
            }
        }
        self.folds.extend(folds.into_iter().flatten());
    }

    pub(crate) fn tabs(&self) -> impl Iterator<Item = &PanelTab> {
        self.blocks
            .iter()
            .filter_map(|block| match block {
                PanelBlock::Tabs(strip) => Some(strip.tabs.iter()),
                PanelBlock::Rows(_) | PanelBlock::Section(_) => None,
            })
            .flatten()
    }

    pub(crate) fn take_events(&mut self) -> Vec<DebugEvent> {
        std::mem::take(&mut self.events)
    }

    pub(crate) fn tab_title(&self, id: u32) -> Option<String> {
        self.tabs().find(|t| t.id == id).map(|t| t.title.clone())
    }

    pub(crate) fn next_tab(&mut self) -> Option<u32> {
        let ids: Vec<_> = self.tabs().map(|tab| tab.id).collect();
        let current = ids
            .iter()
            .position(|id| Some(*id) == self.selected)
            .unwrap_or(0);
        let next = ids.get(current + 1).or_else(|| ids.first()).copied()?;
        self.activate(Setting::Page(next), 0.);
        Some(next)
    }

    pub(crate) fn home(&mut self) {
        self.page = None;
        self.changes = false;
        self.list = None;
        self.slide = None;
    }

    pub(crate) fn back(&mut self) -> bool {
        if self.list.take().is_some() {
            return true;
        }
        let nested = self.page.is_some() || self.changes;
        self.home();
        nested
    }

    /// Returns true when navigation should start at the top of the new list.
    pub(crate) fn activate(&mut self, setting: Setting, x: f32) -> bool {
        match setting {
            Setting::Back => return self.back(),
            Setting::Changes => self.changes = true,
            Setting::Page(id) => {
                self.home();
                self.selected = Some(id);
                self.page = Some(id);
                self.events.push(DebugEvent::Tab(id));
            }
            Setting::List(id) => self.list = Some(id),
            Setting::Event(event) => {
                if let DebugEvent::Fold { id, collapsed } = &event {
                    self.folds.insert(*id, *collapsed);
                }
                self.events.push(event);
                return self.list.take().is_some();
            }
            Setting::Slider(slider, track) => {
                self.slide = Some((slider, track));
                self.drag(x, true);
                return false;
            }
        }
        true
    }

    pub(crate) fn drag(&mut self, x: f32, held: bool) -> bool {
        let Some((slider, track)) = &mut self.slide else {
            return false;
        };
        if held {
            let fraction = ((x - track.x) / track.w.max(1.)).clamp(0., 1.);
            let value = slider.value_at_fraction(f64::from(fraction));
            if (value - slider.value).abs() > f64::EPSILON {
                self.events.push(DebugEvent::Act(Action::Slide {
                    id: slider.id,
                    value,
                }));
                slider.value = value;
            }
        } else {
            self.slide = None;
        }
        true
    }
}

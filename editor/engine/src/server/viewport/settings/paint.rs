use super::super::toolbar::{DARK, GAP, HOT, LIGHT, LINE, MINT, MUTED, SOFT};
use super::{Item, Kind, Menu, Page, Paint, Pixel, Setting};

fn cross(ui: &mut Paint<'_>, x: f32, y: f32) {
    for n in -4i8..=4 {
        let a = f32::from(n);
        ui.fill(x + a, y + a, 2., 2., MUTED);
        ui.fill(x + a, y - a, 2., 2., MUTED);
    }
}

const ROW: f32 = 36.;
fn number(n: usize) -> f32 {
    f32::from(u16::try_from(n).unwrap_or(u16::MAX))
}

pub(super) struct Layout {
    right: f32,
    top: f32,
    start: f32,
    end: f32,
    pub capacity: usize,
}
impl Layout {
    pub fn new([width, height]: [f32; 2], menu: &Menu) -> Self {
        let right = (width - GAP).min(GAP + 360.);
        let top = if height < 210. { 4. } else { 68. };
        let start = top + if height < 210. { 40. } else { 80. };
        let space = height - start - 20. - if menu.message.is_some() { 106. } else { 0. };
        let capacity = (1..=menu.row_count().min(64))
            .take_while(|&n| number(n) * ROW <= space)
            .count()
            .max(1);
        Self {
            right,
            top,
            start,
            end: start + number(capacity) * ROW,
            capacity,
        }
    }
    pub fn contains(&self, p: Pixel) -> bool {
        (GAP..self.right).contains(&p.x) && (self.top..self.end + 6.).contains(&p.y)
    }
    pub fn row(&self, p: Pixel, offset: usize) -> Option<usize> {
        if !self.contains(p) || p.y < self.start {
            return None;
        }
        (0..self.capacity)
            .find(|i| p.y < self.start + number(i + 1) * ROW)
            .map(|i| offset + i)
    }
    pub fn back(&self, p: Pixel) -> bool {
        p.y < self.top + 40.
    }
    pub fn clear(&self, p: Pixel) -> bool {
        p.y >= self.top + 40. && p.y < self.start && p.x > self.right - 42.
    }
    pub fn track_start(&self) -> f32 {
        (self.right - 132.).max(GAP + 40.)
    }
    fn track_width(&self) -> f32 {
        (self.right - 68. - self.track_start()).max(1.)
    }
    pub fn slider_value(&self, x: f32, max: usize) -> usize {
        let value = ((x - self.track_start()) / self.track_width()).clamp(0., 1.) * number(max);
        (0..max).find(|i| number(*i) + 0.5 > value).unwrap_or(max)
    }

    fn header(&self, ui: &mut Paint<'_>, menu: &Menu) {
        let x = GAP + 16.;
        let y = self.top + 21.;
        let title = if let Page::Choice(key) = menu.here.page {
            menu.prefs.control(key).label
        } else {
            menu.here.page.title()
        };
        ui.card(GAP, self.top, self.right - GAP, self.end - self.top + 6.);
        if menu.stack.is_empty() {
            ui.text(x, y, self.right - x - 42., title, LIGHT, DARK);
            cross(ui, self.right - 25., y);
        } else {
            ui.arrow(x, y, -1., MINT);
            ui.text(x + 20., y, self.right - x - 31., title, LIGHT, DARK);
        }
        if self.start - self.top > 50. {
            ui.round(GAP + 9., self.top + 41., self.right - GAP - 18., 30., SOFT);
            let query = &menu.here.search;
            if query.is_empty() {
                let range;
                let prompt = if let Page::Limit(limit) = menu.here.page {
                    range = limit.prompt();
                    &range
                } else if menu.here.page == Page::Home {
                    "Type to search settings"
                } else {
                    "Type to filter"
                };
                ui.text(x + 3., y + 35., self.right - x - 12., prompt, MUTED, SOFT);
            } else {
                ui.text(x + 3., y + 35., self.right - x - 44., query, LIGHT, SOFT);
                cross(ui, self.right - 25., y + 35.);
            }
        }
    }
    fn reading(
        &self,
        ui: &mut Paint<'_>,
        menu: &Menu,
        index: usize,
        y: f32,
        bg: super::super::toolbar::Color,
    ) {
        let x = GAP + 16.;
        let right = self.right - 19.;
        if let Some((label, text)) = menu.readings().nth(index - menu.rows.len()) {
            ui.text(x, y, right - x - 105., label, MUTED, bg);
            ui.text(right - 95., y, 95., text, LIGHT, bg);
        } else {
            let message = match (menu.here.page, menu.here.search.is_empty()) {
                (Page::Meshes, true) => "No saved meshes in this project",
                (Page::Checkpoints, true) => "No checkpoints in this scene",
                _ => "No matches",
            };
            ui.text(x, y, right - x, message, MUTED, bg);
        }
    }
    fn control(
        &self,
        ui: &mut Paint<'_>,
        menu: &Menu,
        key: Setting,
        y: f32,
        bg: super::super::toolbar::Color,
    ) -> f32 {
        let right = self.right - 19.;
        let c = menu.prefs.control(key);
        if c.kind == Kind::Toggle {
            let on = c.value != 0;
            ui.round(right - 34., y - 9., 34., 18., if on { MINT } else { LINE });
            ui.round(
                right - if on { 16. } else { 32. },
                y - 7.,
                14.,
                14.,
                if on { DARK } else { LIGHT },
            );
            right - 40.
        } else if c.kind == Kind::Slider {
            let v = menu
                .slider
                .filter(|(k, _)| *k == key)
                .map_or(c.value, |(_, v)| v);
            let start = self.track_start();
            let progress = self.track_width() * number(v) / number(c.max);
            ui.fill(start, y - 2., self.track_width(), 4., LINE);
            ui.fill(start, y - 2., progress, 4., MINT);
            ui.round(start + progress - 6., y - 6., 12., 12., MINT);
            let text = if key == Setting::FpsHz {
                format!("{} Hz", key.option(v))
            } else {
                key.option(v)
            };
            ui.text(right - 38., y, 48., &text, LIGHT, bg);
            start - 9.
        } else {
            let end = right - 145.;
            ui.text(end + 6., y, 122., &c.text, MINT, bg);
            ui.arrow(right - 3., y, 1., MUTED);
            end
        }
    }
    fn draw_row(&self, ui: &mut Paint<'_>, menu: &Menu, index: usize, hover: bool) {
        let y = self.start + ROW * (number(index - menu.here.offset) + 0.5);
        let x = GAP + 16.;
        let right = self.right - 19.;
        let heading = menu
            .rows
            .get(index)
            .is_some_and(|row| row.item == Item::Heading);
        let bg = if !heading && (hover || menu.here.selected == Some(index)) {
            HOT
        } else {
            DARK
        };
        if bg != DARK {
            ui.round(GAP + 7., y - 17., self.right - GAP - 14., 34., bg);
        }
        let Some(row) = menu.rows.get(index) else {
            self.reading(ui, menu, index, y, bg);
            return;
        };
        let mut end = right;
        let mut ink = LIGHT;
        match row.item {
            Item::Setting(key) => {
                end = self.control(ui, menu, key, y, bg);
            }
            Item::Page(Page::Limit(limit)) => {
                let value = limit.text(menu.history.value(limit));
                let left = right - 19. - ui.font.width(&value);
                ui.text(left, y, right - left, &value, MINT, bg);
                ui.arrow(right - 3., y, 1., MUTED);
                end = left - 9.;
            }
            Item::Page(p) => {
                let name = if p == Page::Scenes {
                    menu.catalog
                        .active_scene()
                        .and_then(|i| menu.catalog.scenes().get(i))
                } else if p == Page::Checkpoints {
                    menu.catalog
                        .active_checkpoint()
                        .and_then(|i| menu.catalog.checkpoints().get(i))
                } else {
                    None
                };
                if let Some(name) = name {
                    ui.text(x + 110., y, right - x - 130., name, MINT, bg);
                    end = x + 107.;
                } else {
                    end -= 18.;
                }
                ui.arrow(right - 3., y, 1., MUTED);
            }
            Item::Pick(i) => {
                let current = match menu.here.page {
                    Page::Choice(key) => Some(menu.prefs.control(key).value),
                    Page::Limit(limit) => Some(menu.history.value(limit)),
                    Page::Scenes => menu.catalog.active_scene(),
                    Page::Checkpoints => menu.catalog.active_checkpoint(),
                    Page::Home
                    | Page::Scene
                    | Page::Rendering
                    | Page::Scope
                    | Page::Performance
                    | Page::Meshes
                    | Page::Changes
                    | Page::History
                    | Page::Reset => None,
                };
                if current == Some(i) {
                    ink = MINT;
                    ui.round(right - 10., y - 5., 10., 10., MINT);
                }
                if menu.here.page == Page::Meshes {
                    ui.arrow(right - 3., y, 1., MUTED);
                }
                end -= 20.;
            }
            Item::Hold if menu.holding => {
                ink = MINT;
                ui.text(right - 50., y, 50., &menu.held.to_string(), ink, bg);
                end -= 50.;
            }
            Item::Info => ink = MUTED,
            Item::Heading => ink = MINT,
            Item::Record(i) => {
                let entry = &menu.history.records[i];
                let left = right - ui.font.width(&entry.meta);
                ui.text(x, y - 8., left - x - 9., &entry.title, LIGHT, bg);
                ui.text(left, y - 8., right - left, &entry.meta, MUTED, bg);
                ui.text(x, y + 8., right - x, &entry.subtitle, MUTED, bg);
                return;
            }
            Item::Change(_) | Item::Hold | Item::Reset | Item::Back => (),
        }
        let label = if matches!(row.item, Item::Pick(_)) && ui.font.width(&row.label) > end - x {
            format!("...{}", ui.font.tail(&row.label, end - x - 14.))
        } else {
            row.label.clone()
        };
        ui.text(x, y, end - x, &label, ink, bg);
    }
}

impl Menu {
    pub(in crate::server::viewport) fn paint(
        &mut self,
        ui: &mut Paint<'_>,
        size: [f32; 2],
        at: Pixel,
    ) {
        let l = Layout::new(size, self);
        self.here.offset = self
            .here
            .offset
            .min(self.row_count().saturating_sub(l.capacity));
        l.header(ui, self);
        let hovered = l.row(at, self.here.offset);
        for i in self.here.offset..self.here.offset + l.capacity {
            l.draw_row(ui, self, i, hovered == Some(i));
        }
        if self.row_count() > l.capacity {
            let scale = (l.end - l.start) / number(self.row_count());
            ui.fill(l.right - 6., l.start, 3., l.end - l.start, SOFT);
            ui.fill(
                l.right - 6.,
                l.start + scale * number(self.here.offset),
                3.,
                (scale * number(l.capacity)).max(3.),
                MUTED,
            );
        }
        if let Some(text) = &self.message {
            ui.message(l.end + 10., l.right - GAP, text);
        }
    }
}

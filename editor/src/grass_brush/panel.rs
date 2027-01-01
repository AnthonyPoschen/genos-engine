//! The control rectangles used for drawing also drive hit testing.
use super::{Mode, Point, gallery, LiveScene, Value, Plant, Grass, Picture, Path, Brush, Link, boundary, studio, EditorInput, ScreenRect, Draft, ScreenLine};
use genos_ui::{Rect, WorkspaceFont};
mod slider;
use slider::Slider;
type Colour = [f32; 3];
const BG: Colour = [0.087, 0.165, 0.227];
const ROW: Colour = [0.13, 0.23, 0.30];
const KEY: Colour = [0.20, 0.33, 0.42];
const TEXT: Colour = [0.94, 0.98, 1.];
const DIM: Colour = [0.69, 0.80, 0.86];
const MINT: Colour = [0.42, 0.97, 0.87];
const GOLD: Colour = [1., 0.78, 0.42];
const LEFT: f32 = 14.;
const TOP: f32 = 68.;
const WIDTH: f32 = 362.;
const PAGE: usize = 9;
const ROWS: usize = 8;

#[derive(Clone, Copy)]
enum Action {
    Block,
    Slide(Slider, Rect),
    ClearMix,
    Toggle,
    Mode(Mode),
    Show,
    Select(usize),
    EditGroup(usize),
    Locate(usize),
    Frame,
    Scroll(bool),
    All,
    Polygons,
    Back,
    Ground,
    Local,
    Raise,
    EditFlora,
    Studio,
    MakeTemplate,
    AddTerrain,
    Apply,
    DeleteZone,
    ConfirmDelete,
    CancelDelete,
    Undo,
    Save,
    Focus(usize),
    Duplicate,
    Remove,
    Browse(bool),
    Dismiss,
    Page(bool),
    Choose(usize),
    Change(Field, bool),
    Corner(bool),
    Pop,
}
#[derive(Clone, Copy, PartialEq)]
enum Field {
    Density,
    Template,
    Seed,
    PatchScale,
    Terrain,
    Share,
    Coverage,
    ClumpMin,
    ClumpMax,
    Height,
    Radius,
    Weight,
    Min,
    Max,
}
#[derive(Clone)]
struct ZoneRow {
    id: usize,
    code: String,
    label: String,
    distance: Option<String>,
}
pub(super) struct Panel {
    pub enabled: bool,
    pub show: bool,
    pub browse: bool,
    pub focus: usize,
    pub(super) has_templates: bool,
    replace: bool,
    page: usize,
    labels: std::collections::HashMap<String, String>,
    pub(super) library: Vec<String>,
    nearby: Vec<ZoneRow>,
    pub point: Option<Point>,
    pub offset: usize,
    pub polygons: bool,
    total: usize,
    hits: Vec<(Rect, Action)>,
    capture: bool,
    drag: Option<(Slider, Rect)>,
    cursor: Point,
    pub(super) font: WorkspaceFont,
    pub(super) gallery: gallery::Gallery,
}
impl Panel {
    pub fn new(live: &LiveScene) -> Result<Self, String> {
        let mut labels = std::collections::HashMap::new();
        let mut library: Vec<_> = (0..8).map(|i| format!("grass:{i}")).collect();
        library.extend((0..8).map(|i| format!("grass:dense:{i}")));
        let dir = super::scene_dir(live);
        let file = dir.join(format!("{}.flora.json", live.scene_name()));
        if file.is_file() {
            let json =
                genos_json::parse(&std::fs::read_to_string(&file).map_err(|e| e.to_string())?)?;
            for entry in json
                .get("meshes")
                .and_then(Value::as_array)
                .ok_or("expected flora meshes")?
            {
                let id = entry
                    .as_str()
                    .filter(|s| !s.trim().is_empty())
                    .ok_or("invalid flora mesh")?;
                if let Some(label) = json
                    .get("labels")
                    .and_then(|l| l.get(id))
                    .and_then(Value::as_str)
                {
                    labels.insert(id.to_owned(), label.to_owned());
                }
                if !library.iter().any(|name| name == id) {
                    library.push(id.to_owned());
                }
            }
        }
        Ok(Self {
            enabled: false,
            show: true,
            browse: false,
            focus: 0,
            has_templates: live
                .terrain_grass()
                .is_some_and(|g| g.template_names().next().is_some()),
            replace: false,
            page: 0,
            labels,
            library,
            nearby: vec![],
            offset: 0,
            total: 0,
            polygons: false,
            point: None,
            hits: vec![],
            capture: false,
            drag: None,
            cursor: [0.; 2],
            font: WorkspaceFont::new(&genos_ui::desktop_face()),
            gallery: gallery::Gallery::new(dir),
        })
    }
    pub(super) fn label(&self, id: &str) -> String {
        self.labels.get(id).cloned().unwrap_or_else(|| title(id))
    }
    pub fn remember(&mut self, plants: &[Plant]) {
        for p in plants {
            if !self.library.contains(&p.id) {
                self.library.push(p.id.clone());
            }
        }
    }
    pub(super) fn scan(&mut self, grass: &Grass, pic: Picture) {
        let mut entries = Vec::new();
        for (i, stroke) in grass.strokes().iter().enumerate() {
            if stroke.density == 0 || (self.polygons && grass.polygon(i).is_none()) {
                continue;
            }
            if self.point.is_some_and(|p| !grass.contains_point(i, p)) {
                continue;
            }
            let d = (stroke.center[0] - pic.eye.x).hypot(stroke.center[1] - pic.eye.z);
            entries.push((i, d));
        }
        self.total = entries.len();
        self.offset = self.offset.min(self.total.saturating_sub(1) / ROWS * ROWS);
        if self.point.is_some() {
            entries.reverse();
        } else {
            entries.sort_unstable_by(|a, b| a.1.total_cmp(&b.1).then(b.0.cmp(&a.0)));
        }
        self.nearby = entries
            .into_iter()
            .skip(self.offset)
            .take(ROWS)
            .map(|(i, d)| {
                if let (Some(_), Some(name)) = (self.point, grass.template(i)) {
                    return ZoneRow {
                        id: i,
                        code: if grass.is_plant_layer(i) { "Plants" } else { "Ground" }.into(),
                        label: name.into(),
                        distance: None,
                    };
                }
                let kind = if grass.polygon(i).is_some() {
                    "Poly"
                } else {
                    "Disc"
                };
                let species = grass
                    .mix(i)
                    .into_iter()
                    .max_by_key(|(_, w)| *w)
                    .filter(|(id, _)| !id.starts_with("grass:"))
                    .map_or_else(
                        || {
                            if grass.is_litter(i) {
                                "Leaf litter".into()
                            } else {
                                "Grass".into()
                            }
                        },
                        |(id, _)| self.label(&id),
                    );
                let label: String = grass
                    .template(i)
                    .unwrap_or(&species)
                    .chars()
                    .take(14)
                    .collect();
                let range = if d >= 1000. {
                    format!("{:.1} km", d / 1000.)
                } else {
                    format!("{d:.0} m")
                };
                ZoneRow {
                    id: i,
                    code: format!("#{}", i + 1),
                    label: format!("{kind}   {label}"),
                    distance: Some(range),
                }
            })
            .collect();
    }
    fn scroll(&mut self, next: bool) {
        if next && self.offset + ROWS < self.total {
            self.offset += ROWS;
        } else if !next {
            self.offset = self.offset.saturating_sub(ROWS);
        }
    }
}
fn title(id: &str) -> String {
    if let Some(bundle) = genos_foliage::grass::GrassBundle::parse(id) {
        let label = if bundle.dense { "Dense grass" } else { "Grass bundle" };
        return format!("{label} {}", bundle.form + 1);
    }
    let stem = Path::new(id)
        .file_stem()
        .and_then(|v| v.to_str())
        .unwrap_or(id);
    let Some((name, seed)) = stem
        .rsplit_once('-')
        .filter(|(_, s)| s.parse::<u32>().is_ok())
    else {
        return stem.replace('-', " ");
    };
    format!(
        "{}  {}",
        name.replace('-', " "),
        &seed[seed.len().saturating_sub(4)..]
    )
}
fn inside(r: &Rect, [x, y]: Point) -> bool {
    x >= r.x && y >= r.y && x < r.x + r.w && y < r.y + r.h
}
fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect { x, y, w, h }
}
fn cycle(i: usize, len: usize, next: bool) -> usize {
    (i + if next { 1 } else { len - 1 }) % len
}
fn number(i: usize) -> f32 {
    f32::from(u16::try_from(i).unwrap_or_default())
}
impl Brush {
    fn change(&mut self, field: Field, increase: bool, large: bool) {
        let step = if large { 10u16 } else { 1 };
        let shift = if increase {
            f32::from(step)
        } else {
            -f32::from(step)
        };
        let change = |v: u32| {
            if increase {
                v.saturating_add(step.into())
            } else {
                v.saturating_sub(step.into()).max(1)
            }
        };
        let s = &mut self.draft.stroke;
        match field {
            Field::Coverage => {
                if let Some(row) = self.draft.link.as_mut().and_then(Link::editing_mut) {
                    row.coverage = ((row.coverage * 10000. + f64::from(shift) * 100.).round()
                        / 10000.)
                        .clamp(0., 1.);
                }
            }
            Field::Seed => {
                s.seed = if increase {
                    s.seed.wrapping_add(step.into())
                } else {
                    s.seed.wrapping_sub(step.into())
                }
            }
            Field::Template | Field::Terrain => {}
            Field::PatchScale => {
                if let Some(link) = &mut self.draft.link {
                    if self.panel.focus < link.rows.len() {
                        link.scale = (link.scale + shift * 0.1).clamp(0.1, 10.);
                    }
                }
            }
            Field::Share | Field::ClumpMin | Field::ClumpMax => {
                let Some(row) = self
                    .draft
                    .link
                    .as_mut()
                    .and_then(|l| l.rows.get_mut(self.panel.focus))
                else {
                    return;
                };
                if field == Field::Share {
                    row.weight = change(row.weight);
                } else if field == Field::ClumpMin {
                    row.clump[0] = (row.clump[0] + shift).clamp(1., row.clump[1]);
                } else {
                    row.clump[1] = (row.clump[1] + shift).clamp(row.clump[0], 10000.);
                }
            }
            Field::Density => s.density = change(s.density).min(225),
            Field::Radius => s.radius = (s.radius + shift * 0.1).clamp(0.1, 32768.),
            Field::Height => {
                let h = (s.length[1] + shift * 0.05).clamp(0.03, 30.);
                s.length = [s.length[0] * h / s.length[1], h];
            }
            Field::Weight | Field::Min | Field::Max => {
                let Some(plant) = self.draft.plants_mut().get_mut(self.panel.focus) else {
                    return;
                };
                if field == Field::Weight {
                    plant.weight = change(plant.weight);
                } else if field == Field::Min {
                    plant.scale[0] =
                        (plant.scale[0] + shift * 0.1).clamp(0.05, plant.scale[1].max(0.05));
                } else {
                    plant.scale[1] = (plant.scale[1] + shift * 0.1)
                        .clamp(plant.scale[0], plant.scale[0].max(40.));
                }
            }
        }
    }
    fn action(&mut self, live: &mut LiveScene, a: Action, large: bool) -> Result<(), String> {
        let focus = self.panel.focus;
        match a {
            Action::ClearMix => {
                self.draft.plants_mut().clear();
                self.panel.focus = 0;
            }
            Action::Slide(slider, track) => {
                self.panel.drag = Some((slider, track));
                return Ok(());
            }
            Action::Block => return Ok(()),
            Action::Toggle => {
                self.toggle();
                return Ok(());
            }
            Action::Corner(add) => return self.edit_corner(add),
            Action::Dismiss => {
                self.panel.browse = false;
                return Ok(());
            }
            Action::Mode(mode) => {
                if self.dirty {
                    return Err("Apply changes or cancel first".into());
                }
                if mode == Mode::Select {
                    self.reset();
                    return Ok(());
                }
                self.mode = mode;
                self.draft.id = None;
                if self.draft.link.is_some() {
                    self.draft.stroke.seed = super::zone_seed(live.terrain_grass());
                }
                self.draft.polygon.clear();
                self.boundary = boundary::Boundary::default();
                if mode == Mode::Paint {
                    self.draft.stroke.radius = self.draft.stroke.radius.min(8.);
                }
                self.note.clear();
                return Ok(());
            }
            Action::Frame => {
                self.frame_zone = true;
                return Ok(());
            }
            Action::Scroll(next) => {
                self.panel.scroll(next);
                return Ok(());
            }
            Action::All | Action::Polygons => {
                self.panel.point = None;
                self.panel.polygons = matches!(a, Action::Polygons);
                self.panel.offset = 0;
                return Ok(());
            }
            Action::Show => {
                self.panel.show = !self.panel.show;
                return Ok(());
            }
            Action::Back => {
                if self.dirty {
                    self.cancel(live);
                } else {
                    self.reset();
                }
                return Ok(());
            }
            Action::Select(i) | Action::Locate(i) | Action::EditGroup(i) => {
                if let Some(g) = live.terrain_grass() {
                    if i < g.strokes().len() {
                        self.select(g, i);
                        self.frame_zone = matches!(a, Action::Locate(_));
                        if matches!(a, Action::EditGroup(_)) && self.draft.id == Some(i) {
                            return self.open_studio(live);
                        }
                    }
                }
                return Ok(());
            }
            Action::Save => {
                if self.dirty {
                    self.apply(live)?;
                }
                live.save_grass()?;
                self.note = "Saved to scene".into();
                return Ok(());
            }
            Action::DeleteZone => {
                self.confirming_delete = !self.dirty && self.draft.id.is_some();
                return Ok(());
            }
            Action::ConfirmDelete => return self.delete_zone(live),
            Action::CancelDelete => {
                self.confirming_delete = false;
                return Ok(());
            }
            Action::Apply => return self.apply(live),
            Action::Undo => return self.undo_last(live),
            Action::Change(Field::Terrain, up) => {
                if let Some(link) = &self.draft.link {
                    self.panel.focus = cycle(focus, link.rows.len(), up);
                }
                return Ok(());
            }
            Action::Local | Action::Change(Field::Template, _) => {
                if self.draft.link.as_ref().is_some_and(Link::changed) {
                    return Err("Apply or cancel template edits first".into());
                }
                self.draft.link = if matches!(a, Action::Local) {
                    None
                } else {
                    let grass = live.terrain_grass().ok_or("No terrain")?;
                    let names: Vec<_> = grass.template_names()
                        .filter(|name| self.mode == Mode::Draw || !grass.is_plant_template(name))
                        .collect();
                    let current = self.draft.link.as_ref();
                    if current.is_none() && self.draft.id.is_none() {
                        self.draft.stroke.seed = super::zone_seed(Some(grass));
                    }
                    let index = current
                        .and_then(|l| names.iter().position(|&name| name == l.name))
                        .map_or(0, |i| {
                            cycle(i, names.len(), matches!(a, Action::Change(_, true)))
                        });
                    let name = names.get(index).ok_or("No templates in this scene")?;
                    Some(Link::load(grass, name, current.map_or(1., |l| l.scale))?)
                };
                let plants = self.draft.link.as_ref().is_some_and(|link| {
                    live.terrain_grass().is_some_and(|g| g.is_plant_template(&link.name))
                });
                if plants && !self.draft.plant_layer {
                    self.draft.stroke.density = 100;
                }
                self.draft.plant_layer = plants;
                self.draft.formation = self.draft.link.as_ref().and_then(|link| {
                    live.terrain_grass()?.rock_formation(&link.name)
                });
                self.panel.focus = 0;
            }
            Action::Studio => return self.open_studio(live),
            Action::MakeTemplate => {
                let grass = live.terrain_grass().ok_or("No terrain")?;
                self.draft.link = Some(Link::from_zone(grass, &self.draft)?);
                self.panel.focus = 0;
            }
            Action::AddTerrain => {
                let grass = live.terrain_grass().ok_or("No terrain")?;
                let link = self.draft.link.as_mut().ok_or("Select a template first")?;
                link.add_soil(grass)?;
                self.panel.focus = link.rows.len() - 1;
            }
            Action::Raise => self.draft.raise = !self.draft.raise,
            Action::EditFlora => {
                let link = self.draft.link.as_mut().ok_or("Select a template first")?;
                if let Some(index) = link.editor.take() {
                    self.panel.focus = index;
                } else {
                    link.editor = Some(focus);
                    self.panel.focus = 0;
                    self.panel.remember(self.draft.plants());
                }
                return Ok(());
            }
            Action::Ground => {
                if let Some(row) = self.draft.link.as_mut().and_then(Link::editing_mut) {
                    let grass = live.terrain_grass().ok_or("No terrain")?;
                    let mut names = studio::FLOORS
                        .into_iter()
                        .chain(grass.materials().map(|(name, _)| name));
                    names.find(|name| *name == row.ground);
                    row.ground = names.next().unwrap_or(studio::FLOORS[0]).into();
                } else {
                    self.draft.litter = !self.draft.litter;
                }
            }
            Action::Focus(i) => {
                self.panel.focus = i;
                return Ok(());
            }
            Action::Duplicate => {
                if let Some(p) = self.draft.plants().get(focus).cloned() {
                    self.draft.plants_mut().insert(focus + 1, p);
                    self.panel.focus += 1;
                }
            }
            Action::Remove => {
                if focus < self.draft.plants().len() {
                    self.draft.plants_mut().remove(focus);
                    self.panel.focus = focus.min(self.draft.plants().len().saturating_sub(1));
                }
            }
            Action::Browse(replace) => {
                self.panel.replace = replace;
                self.panel.browse = true;
                self.panel.page = if replace {
                    self.draft
                        .plants()
                        .get(focus)
                        .and_then(|p| self.panel.library.iter().position(|id| id == &p.id))
                        .unwrap_or_default()
                        / PAGE
                } else {
                    0
                };
                return Ok(());
            }
            Action::Page(next) => {
                self.panel.page = if next {
                    (self.panel.page + 1).min((self.panel.library.len() - 1) / PAGE)
                } else {
                    self.panel.page.saturating_sub(1)
                };
                return Ok(());
            }
            Action::Choose(i) => {
                let id = self.panel.library[i].clone();
                let tree = |id: &str| {
                    live.terrain_grass()
                        .is_some_and(|grass| grass.is_tree_mesh(id))
                };
                let scale = if tree(&id) {
                    let base = self.draft.stroke.length[1];
                    if self.mode == Mode::Paint && self.draft.plants().is_empty() {
                        self.draft.stroke.radius = self.draft.stroke.radius.max(10.);
                    }
                    if base < 3. {
                        [(7. / base).min(35.), (9. / base).min(40.)]
                    } else {
                        [0.85, 1.2]
                    }
                } else {
                    [0.85, 1.2]
                };
                if self.panel.replace && focus < self.draft.plants().len() {
                    if tree(&self.draft.plants()[focus].id) != tree(&id) {
                        self.draft.plants_mut()[focus].scale = scale;
                    }
                    self.draft.plants_mut()[focus].id = id;
                } else {
                    self.panel.focus = self.draft.plants().len();
                    self.draft.plants_mut().push(Plant {
                        id,
                        weight: 1,
                        scale,
                    });
                }
                self.panel.browse = false;
            }
            Action::Change(f, up) => self.change(f, up, large),
            Action::Pop => {
                self.draft.polygon.pop();
                self.dirty = !self.draft.polygon.is_empty();
                return Ok(());
            }
        }
        self.dirty = self.mode != Mode::Paint;
        self.note.clear();
        Ok(())
    }
    pub(super) fn menu(
        &mut self,
        live: &mut LiveScene,
        p: &mut EditorInput,
        prev: [bool; 3],
    ) -> bool {
        self.panel.cursor = [p.x, p.y];
        let click = p.buttons[0] && !prev[0];
        if !p.buttons[0] {
            self.panel.capture = false;
            self.panel.drag = None;
        }
        let target = self
            .panel
            .hits
            .iter()
            .rev()
            .find(|(r, _)| inside(r, self.panel.cursor))
            .map(|(_, a)| *a);
        let modal = self.boundary.popup.is_some() || self.panel.browse || self.confirming_delete;
        if target.is_none() && !modal && !self.panel.capture {
            return false;
        }
        self.boundary.hover = match target {
            Some(Action::Select(id) | Action::Locate(id) | Action::EditGroup(id)) => Some(id),
            _ => None,
        };
        if click {
            self.panel.capture = true;
            if let Some(a) = target.filter(|a| {
                if self.confirming_delete {
                    return matches!(a, Action::ConfirmDelete | Action::CancelDelete);
                }
                !modal
                    || matches!(
                        a,
                        Action::Corner(_) | Action::Choose(_) | Action::Dismiss | Action::Page(_)
                    )
            }) {
                if let Err(e) = self.action(live, a, p.ctrl) {
                    self.note = e;
                }
            } else {
                self.confirming_delete = false;
                self.boundary.popup = None;
                self.panel.browse = false;
            }
        }
        if let Some((slider, track)) = self.panel.drag {
            if self.active && self.draft.plant_layer && !modal {
                let fraction = ((p.x - track.x) / track.w).clamp(0., 1.);
                if slider.set(&mut self.draft, fraction) {
                    self.dirty = true;
                    self.note.clear();
                }
            } else {
                self.panel.drag = None;
            }
        } else if !modal && p.wheel != 0. {
            if self.mode == Mode::Select && self.draft.id.is_none() && p.y >= TOP {
                self.panel.scroll(p.wheel < 0.);
            } else if let Some(Action::Slide(slider, _)) = target {
                let delta = p.wheel.signum() * if p.ctrl { 0.1 } else { 0.01 };
                let fraction = slider.fraction(&self.draft) + delta;
                if slider.set(&mut self.draft, fraction) {
                    self.dirty = true;
                    self.note.clear();
                }
            } else if let Some(Action::Change(f, _)) = target {
                let _ = self.action(live, Action::Change(f, p.wheel > 0.), p.ctrl);
            }
        }
        p.buttons[0] = false;
        p.buttons[1] = false;
        p.wheel = 0.;
        true
    }
}

struct Ui<'a> {
    out: &'a mut Vec<ScreenRect>,
    panel: &'a mut Panel,
}
impl Ui<'_> {
    fn template(&mut self, x: f32, y: f32, w: f32, d: &Draft, link: &Link) {
        self.step(
            x,
            y + 115.,
            w,
            &format!("Template   {}", link.name),
            Field::Template,
        );
        self.step(
            x,
            y + 151.,
            w,
            &format!("Zone seed   {}", d.stroke.seed),
            Field::Seed,
        );
        self.step(
            x,
            y + 187.,
            w,
            &format!("Zone patch size   {:.2}x", link.scale),
            Field::PatchScale,
        );
        let Some(row) = link.rows.get(self.panel.focus) else {
            return;
        };
        self.text(
            rect(x, y + 228., w, 28.),
            if d.id.is_some() {
                "Shared settings affect all linked zones"
            } else {
                "Select a saved zone to edit this template"
            },
            GOLD,
            BG,
        );
        self.step(
            x,
            y + 260.,
            w,
            &format!(
                "{}/{}   {}",
                self.panel.focus + 1,
                link.rows.len(),
                row.terrain
            ),
            Field::Terrain,
        );
        if d.id.is_some() {
            self.step(
                x,
                y + 296.,
                200.,
                &format!("Weight {}", row.weight),
                Field::Share,
            );
            self.button(
                rect(x + 206., y + 296., 134., 30.),
                "Edit terrain",
                Action::EditFlora,
                false,
            );
            self.step(
                x,
                y + 332.,
                w,
                &format!("Min clump   {:.1} m", row.clump[0]),
                Field::ClumpMin,
            );
            self.step(
                x,
                y + 368.,
                w,
                &format!("Max clump   {:.1} m", row.clump[1]),
                Field::ClumpMax,
            );
        } else {
            self.text(
                rect(x, y + 300., w, 30.),
                &format!(
                    "Weight {}    /    {:.1} to {:.1} m",
                    row.weight, row.clump[0], row.clump[1]
                ),
                TEXT,
                BG,
            );
        }
    }
    fn mix(&mut self, x: f32, y: f32, w: f32, d: &Draft) {
        let focus = self.panel.focus;
        let count = d.plants().len();
        if self.panel.has_templates && d.link.is_none() {
            self.button(
                rect(x, y + 115., 106., 30.),
                "Template",
                Action::Change(Field::Template, true),
                false,
            );
        } else {
            self.text(
                rect(x, y + 115., 112., 32.),
                &format!("Plant mix   /   {count}"),
                DIM,
                BG,
            );
        }
        self.button(
            rect(x + 211., y + 115., 129., 30.),
            "+ Browse",
            Action::Browse(false),
            false,
        );
        self.button(
            rect(x + 112., y + 115., 93., 30.),
            "Clear mix",
            Action::ClearMix,
            false,
        );
        let first = focus.saturating_sub(1).min(count.saturating_sub(3));
        for (i, plant) in d.plants().iter().enumerate().skip(first).take(3) {
            let row = rect(x, y + 151. + number(i - first) * 54., w, 50.);
            let bg = if i == focus { KEY } else { ROW };
            self.panel.hits.push((row, Action::Focus(i)));
            self.fill(row, bg);
            if i == focus {
                self.fill(rect(row.x, row.y, 3., row.h), MINT);
            }
            self.panel
                .gallery
                .draw(self.out, &plant.id, x + 7., row.y + 2., 46., 46.);
            self.text(
                rect(x + 60., row.y + 2., w - 64., 22.),
                &self.panel.label(&plant.id),
                TEXT,
                bg,
            );
            self.text(
                rect(x + 60., row.y + 24., w - 64., 22.),
                &format!(
                    "Weight {}     {:.2} - {:.2}x",
                    plant.weight, plant.scale[0], plant.scale[1]
                ),
                DIM,
                bg,
            );
        }
        if let Some(plant) = d.plants().get(focus) {
            for (i, (label, act)) in [
                ("Replace", Action::Browse(true)),
                ("Duplicate", Action::Duplicate),
                ("Remove", Action::Remove),
            ]
            .into_iter()
            .enumerate()
            {
                self.button(
                    rect(x + number(i) * 115., y + 314., 110., 28.),
                    label,
                    act,
                    false,
                );
            }
            self.step(
                x,
                y + 351.,
                167.,
                &format!("Weight {}", plant.weight),
                Field::Weight,
            );
            self.text(
                rect(x + 177., y + 351., 163., 30.),
                &format!(
                    "{:.2} - {:.2} m",
                    d.stroke.length[0] * plant.scale[0],
                    d.stroke.length[1] * plant.scale[1]
                ),
                MINT,
                BG,
            );
            self.step(
                x,
                y + 387.,
                167.,
                &format!("Min {:.2}x", plant.scale[0]),
                Field::Min,
            );
            self.step(
                x + 173.,
                y + 387.,
                167.,
                &format!("Max {:.2}x", plant.scale[1]),
                Field::Max,
            );
        }
    }

    fn fill(&mut self, r: Rect, color: Colour) {
        self.out.push(ScreenRect {
            x: r.x,
            y: r.y,
            w: r.w,
            h: r.h,
            color,
        });
    }
    fn text(&mut self, r: Rect, label: &str, fg: Colour, bg: Colour) {
        self.panel.font.paint(r, label, fg, bg, |p| {
            self.out.push(ScreenRect {
                x: p.x,
                y: p.y,
                w: p.w,
                h: p.h,
                color: p.color,
            });
        });
    }
    fn button(&mut self, r: Rect, label: &str, a: Action, active: bool) {
        let bg = if active {
            MINT
        } else if inside(&r, self.panel.cursor) {
            [0.27, 0.45, 0.55]
        } else {
            KEY
        };
        self.panel.hits.push((r, a));
        self.fill(r, bg);
        let gap = ((r.w - self.panel.font.width(label)) * 0.5).max(5.).round();
        self.text(
            rect(r.x + gap, r.y, r.w - gap - 3., r.h),
            label,
            if active { BG } else { TEXT },
            bg,
        );
    }
    fn slider(&mut self, x: f32, y: f32, w: f32, slider: Slider, draft: &Draft) {
        let row = rect(x, y, w, 30.);
        let track = rect(x + 149., y, w - 160., 30.);
        let hit = rect(track.x - 9., y, track.w + 18., track.h);
        self.panel.hits.push((hit, Action::Slide(slider, track)));
        self.fill(row, ROW);
        self.text(rect(x + 7., y, 133., 30.), &slider.label(draft), TEXT, ROW);
        let filled = track.w * slider.fraction(draft);
        self.fill(rect(track.x, y + 13., track.w, 4.), KEY);
        if filled > 0. {
            self.fill(rect(track.x, y + 13., filled, 4.), MINT);
        }
        let active = self.panel.drag.is_some_and(|(s, _)| s == slider) || inside(&hit, self.panel.cursor);
        self.fill(rect(track.x + filled - 5., y + 4., 10., 22.), if active { MINT } else { TEXT });
    }
    fn step(&mut self, x: f32, y: f32, w: f32, label: &str, f: Field) {
        self.fill(rect(x, y, w, 30.), ROW);
        self.text(rect(x + 7., y, w - 70., 30.), label, TEXT, ROW);
        for up in [false, true] {
            self.button(
                rect(x + w - if up { 28. } else { 58. }, y, 28., 30.),
                if up { "+" } else { "-" },
                Action::Change(f, up),
                false,
            );
        }
    }
    fn library(&mut self, size: Point) {
        let w = (size[0] - LEFT - WIDTH - 28.).clamp(294., 516.);
        let x = if size[0] < 700. {
            LEFT
        } else {
            LEFT + WIDTH + 8.
        };
        let h = (size[1] - TOP - 30.).clamp(300., 530.);
        let r = rect(x, TOP, w, h);
        self.panel.hits.push((r, Action::Block));
        self.fill(r, BG);
        self.text(
            rect(x + 14., TOP + 4., w - 60., 35.),
            if self.panel.replace {
                "Replace plant"
            } else {
                "Add a plant"
            },
            MINT,
            BG,
        );
        self.button(
            rect(x + w - 42., TOP + 6., 34., 28.),
            "X",
            Action::Dismiss,
            false,
        );
        let cw = (w - 36.) / 3.;
        let ch = (h - 100.) / 3.;
        for i in 0..PAGE {
            let idx = self.panel.page * PAGE + i;
            let Some(id) = self.panel.library.get(idx).cloned() else {
                break;
            };
            let x = x + 10. + number(i % 3) * (cw + 8.);
            let y = TOP + 44. + number(i / 3) * (ch + 5.);
            let card = rect(x, y, cw, ch);
            let bg = if inside(&card, self.panel.cursor) {
                KEY
            } else {
                ROW
            };
            self.panel.hits.push((card, Action::Choose(idx)));
            self.fill(card, bg);
            self.panel
                .gallery
                .draw(self.out, &id, x + 4., y + 4., cw - 8., ch - 36.);
            self.text(
                rect(x + 7., y + ch - 30., cw - 14., 27.),
                &self.panel.label(&id),
                TEXT,
                bg,
            );
        }
        let y = TOP + h - 38.;
        self.button(
            rect(x + 10., y, 60., 30.),
            "Prev",
            Action::Page(false),
            false,
        );
        self.button(
            rect(x + w - 70., y, 60., 30.),
            "Next",
            Action::Page(true),
            false,
        );
        self.text(
            rect(x + 80., y, w - 152., 30.),
            &format!(
                "{} plants    /    {} of {}",
                self.panel.library.len(),
                self.panel.page + 1,
                self.panel.library.len().div_ceil(PAGE)
            ),
            DIM,
            BG,
        );
    }
}
impl Brush {
    pub(super) fn draw_lines(&self, out: &mut Vec<ScreenLine>) {
        if self.panel.browse {
            return;
        }
        for line in &self.boundary.lines {
            let margin = line.width * 0.5 + 1.;
            let touches = |r: &Rect| {
                line.a[0].min(line.b[0]) <= r.x + r.w + margin
                    && line.a[0].max(line.b[0]) >= r.x - margin
                    && line.a[1].min(line.b[1]) <= r.y + r.h + margin
                    && line.a[1].max(line.b[1]) >= r.y - margin
            };
            if line.a[1].min(line.b[1]) < TOP
                || self
                    .panel
                    .hits
                    .iter()
                    .any(|(r, a)| matches!(a, Action::Block) && touches(r))
                || self
                    .boundary
                    .popup
                    .is_some_and(|([x, y], _)| touches(&rect(x, y, 202., 78.)))
            {
                continue;
            }
            out.push(*line);
        }
    }
    pub(super) fn draw_menu(&mut self, out: &mut Vec<ScreenRect>, size: Point) {
        self.panel.hits.clear();
        let mut ui = Ui {
            out,
            panel: &mut self.panel,
        };
        if !self.active {
            return;
        }
        let x = LEFT + 11.;
        let y = TOP;
        let w = WIDTH - 22.;
        let d = &self.draft;
        let select = self.mode == Mode::Select && d.id.is_none();
        let end = y + if select { 544. } else { 554. };
        let body = rect(LEFT, y, WIDTH, end - y);
        ui.panel.hits.push((body, Action::Block));
        ui.fill(body, BG);
        let caption = match self.mode {
            Mode::Draw => format!("New zone   /   {} corners", d.polygon.len()),
            Mode::Paint => "Paint brush".into(),
            Mode::Select => d.id.map_or_else(
                || {
                    if ui.panel.point.is_some() {
                        "Flora layers".into()
                    } else {
                        "Flora zones".into()
                    }
                },
                |i| {
                    format!(
                        "Zone {}   /   {}",
                        i + 1,
                        if d.polygon.is_empty() {
                            "Disc".into()
                        } else {
                            format!("{} corners", d.polygon.len())
                        }
                    )
                },
            ),
        };
        ui.text(rect(x, y + 3., 176., 34.), &caption, MINT, BG);
        if d.id.is_some() {
            ui.button(
                rect(x + 179., y + 5., 72., 28.),
                "Frame",
                Action::Frame,
                false,
            );
        }
        ui.button(
            rect(x + w - 82., y + 5., 82., 28.),
            if select {
                "Close"
            } else if self.dirty {
                "Cancel"
            } else {
                "Back"
            },
            if select { Action::Toggle } else { Action::Back },
            false,
        );
        if select {
            ui.button(
                rect(x, y + 44., 167., 34.),
                "+ New zone",
                Action::Mode(Mode::Draw),
                true,
            );
            ui.button(
                rect(x + 173., y + 44., 167., 34.),
                "Paint brush",
                Action::Mode(Mode::Paint),
                false,
            );
            ui.button(
                rect(x, y + 84., 92., 28.),
                "All zones",
                Action::All,
                !ui.panel.polygons && ui.panel.point.is_none(),
            );
            ui.button(
                rect(x + 98., y + 84., 107., 28.),
                "Polygons",
                Action::Polygons,
                ui.panel.polygons,
            );
            ui.button(
                rect(x + 211., y + 84., 129., 28.),
                if ui.panel.show {
                    "Hide outlines"
                } else {
                    "Show outlines"
                },
                Action::Show,
                false,
            );
            if ui.panel.total == 0 {
                ui.text(
                    rect(x, y + 125., w, 30.),
                    "No zones here. Try All zones or New zone.",
                    DIM,
                    BG,
                );
            }
            let first = if ui.panel.total == 0 {
                0
            } else {
                ui.panel.offset + 1
            };
            let last = ui.panel.offset + ui.panel.nearby.len();
            let range = format!("{first}-{last} of {}", ui.panel.total);
            ui.text(rect(x, y + 397., 180., 30.), &range, DIM, BG);
            if ui.panel.offset > 0 {
                ui.button(
                    rect(x + 182., y + 397., 76., 30.),
                    "Prev",
                    Action::Scroll(false),
                    false,
                );
            }
            if last < ui.panel.total {
                ui.button(
                    rect(x + 264., y + 397., 76., 30.),
                    "Next",
                    Action::Scroll(true),
                    false,
                );
            }
            ui.text(
                rect(x, y + 438., w, 26.),
                "Click terrain to see overlapping layers.",
                DIM,
                BG,
            );
            for i in 0..ui.panel.nearby.len() {
                let ZoneRow { id, code, label, distance } = ui.panel.nearby[i].clone();
                let top = y + 119. + number(i) * 34.;
                let row = rect(x, top, w - 64., 30.);
                let active = self.boundary.hover == Some(id);
                let bg = if active { MINT } else { ROW };
                ui.fill(row, bg);
                ui.panel.hits.push((row, Action::Select(id)));
                ui.text(
                    rect(x + 6., top, 58., 30.),
                    &code,
                    if active { BG } else { MINT },
                    bg,
                );
                ui.text(
                    rect(x + 66., top, if distance.is_some() { 143. } else { 206. }, 30.),
                    &label,
                    if active { BG } else { TEXT },
                    bg,
                );
                let button = rect(x + w - 60., top, 60., 30.);
                if let Some(range) = distance {
                    ui.text(
                        rect(x + 211., top, 64., 30.),
                        &range,
                        if active { BG } else { DIM },
                        bg,
                    );
                    ui.button(button, "Frame", Action::Locate(id), false);
                } else {
                    ui.button(button, "Studio", Action::EditGroup(id), false);
                }
            }
        } else if let Some(link) = d.link.as_ref().filter(|_| d.plant_layer) {
            if self.mode == Mode::Draw {
                ui.step(x, y + 41., w, &link.name, Field::Template);
                ui.button(rect(x, y + 77., w, 30.), "Undo corner", Action::Pop, false);
            } else {
                ui.text(rect(x, y + 41., w, 30.), &link.name, GOLD, BG);
                ui.button(
                    rect(x, y + 77., w, 30.),
                    "Open group in Flora Studio",
                    Action::Studio,
                    true,
                );
            }
            ui.slider(x, y + 115., w, Slider::Density, d);
            ui.step(
                x,
                y + 151.,
                w,
                &format!("Zone seed   {}", d.stroke.seed),
                Field::Seed,
            );
            if d.formation.is_some() {
                for (i, slider) in [Slider::Gap, Slider::Exposure, Slider::Clumping, Slider::Slope].into_iter().enumerate() {
                    ui.slider(x, y + 187. + number(i) * 36., w, slider, d);
                }
                ui.text(rect(x, y + 339., w, 30.), "Slope increases cover on steep faces.", DIM, BG);
                ui.text(rect(x, y + 371., w, 30.), "Exposed sets the height above ground.", DIM, BG);
            } else {
                ui.text(
                    rect(x, y + 195., w, 30.),
                    if self.mode == Mode::Draw {
                        "Click to draw a new planting bed."
                    } else {
                        "Expand the outline to add plants."
                    },
                    DIM,
                    BG,
                );
                ui.text(
                    rect(x, y + 228., w, 30.),
                    "The ground layer stays in place.",
                    DIM,
                    BG,
                );
                for (i, row) in link.rows.iter().take(5).enumerate() {
                    let label = format!("{}   /   {} variants", row.terrain, row.plants.len());
                    ui.text(
                        rect(x, y + 270. + number(i) * 32., w, 30.),
                        &label,
                        TEXT,
                        BG,
                    );
                }
            }
        } else if let Some(row) = d.link.as_ref().and_then(Link::editing) {
            ui.text(
                rect(x, y + 41., w, 30.),
                &format!("Shared terrain   /   {}", row.terrain),
                GOLD,
                BG,
            );
            ui.button(
                rect(x, y + 77., 115., 30.),
                &format!("Floor  {}", row.ground),
                Action::Ground,
                false,
            );
            if row.split {
                ui.text(
                    rect(x + 121., y + 77., 219., 30.),
                    "Densities in Flora Studio",
                    DIM,
                    BG,
                );
            } else {
                ui.step(
                    x + 121.,
                    y + 77.,
                    219.,
                    &format!("Coverage {:.1}%", row.coverage * 100.),
                    Field::Coverage,
                );
            }
            ui.mix(x, y, w, d);
            ui.button(
                rect(x, y + 422., 145., 28.),
                "To template",
                Action::EditFlora,
                false,
            );
            ui.text(
                rect(x + 152., y + 422., w - 152., 28.),
                "Shared by all templates",
                GOLD,
                BG,
            );
        } else {
            ui.step(
                x,
                y + 41.,
                167.,
                &format!("Density {}", d.stroke.density),
                Field::Density,
            );
            ui.step(
                x + 173.,
                y + 41.,
                167.,
                &format!("Base {:.2} m", d.stroke.length[1]),
                Field::Height,
            );
            ui.button(
                rect(x, y + 77., 167., 30.),
                if d.link.is_some() {
                    "Use local mix"
                } else if d.litter {
                    "Floor: Leaf litter"
                } else {
                    "Floor: Grass"
                },
                if d.link.is_some() {
                    Action::Local
                } else {
                    Action::Ground
                },
                false,
            );
            if self.mode == Mode::Draw {
                ui.button(
                    rect(x + 173., y + 77., 167., 30.),
                    "Undo corner",
                    Action::Pop,
                    false,
                );
            } else if d.polygon.is_empty() {
                ui.step(
                    x + 173.,
                    y + 77.,
                    167.,
                    &format!("R {:.1} m", d.stroke.radius),
                    Field::Radius,
                );
            } else {
                ui.text(
                    rect(x + 180., y + 77., 160., 30.),
                    "Drag edges to edit",
                    DIM,
                    BG,
                );
            }
            if let Some(link) = &d.link {
                ui.template(x, y, w, d, link);
            } else {
                ui.mix(x, y, w, d);
            }
            if d.id.is_some() {
                ui.button(
                    rect(x, y + 422., 145., 26.),
                    "Bring to front",
                    Action::Raise,
                    d.raise,
                );
                let slot = rect(x + 154., y + 422., w - 154., 26.);
                match &d.link {
                    None => ui.button(slot, "Make template", Action::MakeTemplate, false),
                    Some(link) if link.rows.len() < 16 => {
                        ui.button(slot, "+ Terrain", Action::AddTerrain, false);
                    }
                    Some(_) => ui.text(slot, "16 terrains", DIM, BG),
                }
            } else {
                ui.text(
                    rect(x, y + 423., w, 26.),
                    if self.mode == Mode::Paint {
                        "Drag to paint. Shift erases."
                    } else {
                        "Click terrain to add at least three corners."
                    },
                    DIM,
                    BG,
                );
            }
        }
        if let Some(id) = self
            .draft
            .id
            .filter(|_| !self.dirty && d.link.as_ref().and_then(Link::editing).is_none())
        {
            if self.confirming_delete {
                ui.fill(rect(x, y + 420., w, 62.), BG);
                ui.text(
                    rect(x, y + 423., w, 26.),
                    &format!("Delete zone {} and its plant mix?", id + 1),
                    GOLD,
                    BG,
                );
                ui.button(
                    rect(x, y + 451., 167., 28.),
                    "Yes, delete zone",
                    Action::ConfirmDelete,
                    false,
                );
                ui.button(
                    rect(x + 173., y + 451., 167., 28.),
                    "Cancel",
                    Action::CancelDelete,
                    true,
                );
                ui.text(
                    rect(x, end - 73., w, 26.),
                    "Earlier paint may show through.",
                    DIM,
                    BG,
                );
                return;
            }
            ui.button(
                rect(x, y + 451., 200., 28.),
                if d.plant_layer { "+ New with this group" } else { "+ New with this mix" },
                Action::Mode(Mode::Draw),
                false,
            );
            ui.button(
                rect(x + 206., y + 451., 134., 28.),
                "Delete zone",
                Action::DeleteZone,
                false,
            );
        }
        let note = if !self.note.is_empty() {
            &self.note
        } else if d.link.as_ref().is_some_and(Link::flora_changed) {
            "Apply updates all uses of this terrain"
        } else if d.link.as_ref().is_some_and(Link::changed) {
            "Apply updates every zone with this template"
        } else if d.plant_layer && self.dirty && (d.id.is_some() || d.polygon.len() >= 3) {
            if d.id.is_some() { "Live preview   /   Apply to keep" } else { "Live preview   /   Create zone to keep" }
        } else if self.mode == Mode::Draw {
            "Create zone closes the outline."
        } else if self.dirty {
            "Unapplied changes"
        } else if select {
            "Scroll the list. Hover to preview a boundary."
        } else if !d.polygon.is_empty() {
            "Right-click an edge to add or remove corners."
        } else {
            "Ctrl adjusts in larger steps."
        };
        ui.text(
            rect(x, end - 73., w, 26.),
            note,
            if self.dirty { GOLD } else { DIM },
            BG,
        );
        ui.button(rect(x, end - 41., 84., 32.), "Undo", Action::Undo, false);
        if !select && self.mode != Mode::Paint {
            ui.button(
                rect(x + 90., end - 41., 118., 32.),
                if self.mode == Mode::Draw {
                    "Create zone"
                } else {
                    "Apply"
                },
                Action::Apply,
                true,
            );
        }
        ui.button(
            rect(x + 214., end - 41., 126., 32.),
            "Save scene",
            Action::Save,
            false,
        );
        if ui.panel.browse {
            ui.library(size);
        }
        if let Some(([x, y], _)) = self.boundary.popup {
            ui.fill(rect(x, y, 202., 78.), BG);
            ui.button(
                rect(x + 5., y + 5., 192., 32.),
                "Add corner",
                Action::Corner(true),
                false,
            );
            ui.button(
                rect(x + 5., y + 41., 192., 32.),
                "Remove nearest corner",
                Action::Corner(false),
                false,
            );
        }
    }
}

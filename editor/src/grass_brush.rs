//! Flora drafts live in map XZ. Only Apply changes the ordered terrain paint.
mod boundary;
mod gallery;
mod panel;
mod planting;
mod template;
mod studio;
use template::Link;

use genos_editor_dock::{EditorInput, EditorKey};
use genos_foliage::grass::{Grass, Stroke};
use genos_gizmo::{Picture, Pixel, Ray};
use genos_json::{array, float, int, object, Value};
use genos_render::{ScreenLine, ScreenRect};
use genos_scene::Vec3;
use genos_scene_program::LiveScene;
use std::path::{Path, PathBuf};

type Point = [f32; 2];

fn scene_dir(live: &LiveScene) -> &Path {
    live.entry()
        .path
        .as_deref()
        .and_then(Path::parent)
        .unwrap_or_else(|| Path::new("."))
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Select,
    Draw,
    Paint,
}
#[derive(Clone, PartialEq)]
struct Plant {
    id: String,
    weight: u32,
    scale: Point,
}
#[derive(Clone, PartialEq)]
struct Draft {
    plant_layer: bool,
    formation: Option<genos_foliage::grass::RockFormation>,
    id: Option<usize>,
    stroke: Stroke,
    polygon: Vec<Point>,
    plants: Vec<Plant>,
    litter: bool,
    link: Option<Link>,
    raise: bool,
}
fn default_mix() -> Vec<Plant> {
    (0..8)
        .map(|i| Plant {
            id: format!("grass:{i}"),
            weight: 10,
            scale: [1.; 2],
        })
        .collect()
}
fn mix_json(plants: &[Plant]) -> Value {
    array(
        plants
            .iter()
            .map(|plant| {
                object([
                    ("mesh", Value::String(plant.id.clone())),
                    ("weight", int(plant.weight.into())),
                    (
                        "scale",
                        array(plant.scale.map(|f| float(f.into())).to_vec()),
                    ),
                ])
            })
            .collect(),
    )
}

fn zone_seed(grass: Option<&Grass>) -> u32 {
    use std::hash::{BuildHasher, RandomState};
    let random = RandomState::new();
    for nonce in 0_u64.. {
        let bytes = random.hash_one(nonce).to_le_bytes();
        let seed = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        if seed != 0 && grass.is_none_or(|g| g.strokes().iter().all(|s| s.seed != seed)) {
            return seed;
        }
    }
    unreachable!()
}

impl Default for Draft {
    fn default() -> Self {
        Self {
            plant_layer: false,
            formation: None,
            id: None,
            stroke: Stroke {
                center: [0.; 2],
                radius: 1.,
                density: 225,
                length: [0.33, 0.55],
                width: 0.025,
                seed: 13,
            },
            polygon: vec![],
            plants: default_mix(),
            litter: false,
            link: None,
            raise: false,
        }
    }
}
impl Draft {
    fn load(grass: &Grass, id: usize) -> Result<Self, String> {
        let scales = grass.scales(id);
        let mut plants: Vec<_> = grass
            .mix(id)
            .into_iter()
            .enumerate()
            .map(|(i, (id, weight))| Plant {
                id,
                weight,
                scale: scales.get(i).copied().unwrap_or([1.; 2]),
            })
            .collect();
        if plants.is_empty() {
            plants = default_mix();
        }
        Ok(Self {
            plant_layer: grass.is_plant_layer(id),
            formation: grass.zone_formation(id).or_else(|| grass.rock_formation(grass.template(id)?)),
            id: Some(id),
            stroke: grass.strokes()[id],
            polygon: grass.polygon(id).unwrap_or_default().to_vec(),
            plants,
            litter: grass.is_litter(id),
            link: grass
                .template(id)
                .map(|name| Link::load(grass, name, grass.patch_scale(id)))
                .transpose()?,
            raise: false,
        })
    }
    fn json(&self, stamp: Option<Point>, erase: bool) -> Result<Value, String> {
        let mut stroke = self.stroke;
        if let Some(p) = stamp {
            stroke.center = p;
        }
        if erase {
            stroke.density = 0;
        }
        let mut value = stroke.to_json();
        let Value::Object(fields) = &mut value else {
            unreachable!()
        };
        let pair = |[a, b]: Point| array(vec![float(a.into()), float(b.into())]);
        if stamp.is_none() && !self.polygon.is_empty() {
            fields.push((
                "polygon".into(),
                array(self.polygon.iter().copied().map(pair).collect()),
            ));
        }
        if !erase {
            if let Some(link) = &self.link {
                fields.push(("template".into(), Value::String(link.name.clone())));
                if let Some(formation) = self.formation {
                    fields.push(("formation".into(), formation.json()));
                }
                fields.push(("patch_scale".into(), float(link.scale.into())));
                return Ok(value);
            }
            if self.plants.is_empty() {
                return Err("Add a plant first".into());
            }
            if self.litter {
                fields.push(("ground".into(), Value::String("litter".into())));
            }
            if self.plants != default_mix() {
                fields.push(("mix".into(), mix_json(&self.plants)));
            }
        }
        Ok(value)
    }
}

pub(super) struct Brush {
    pub active: bool,
    studio: Option<Box<studio::Studio>>,
    mode: Mode,
    draft: Draft,
    plant_preview: planting::Preview,
    dirty: bool,
    frame_zone: bool,
    confirming_delete: bool,
    panel: panel::Panel,
    boundary: boundary::Boundary,
    previous: [bool; 3],
    last: Option<Vec3>,
    undo: Option<Value>,
    note: String,
    out: PathBuf,
}

impl Brush {
    pub fn new(active: bool, out: &Path, live: &LiveScene) -> Result<Self, String> {
        Ok(Self {
            active,
            studio:None,
            mode: if active { Mode::Paint } else { Mode::Select },
            draft: Draft::default(),
            plant_preview: planting::Preview::default(),
            dirty: false,
            frame_zone: false,
            confirming_delete: false,
            panel: panel::Panel::new(live)?,
            boundary: boundary::Boundary::default(),
            previous: [false; 3],
            last: None,
            undo: None,
            note: String::new(),
            out: out.join("foliage"),
        })
    }
    pub fn toggle(&mut self) {
        self.active = !self.active;
        self.confirming_delete = false;
        self.panel.browse = false;
        self.boundary.popup = None;
        self.boundary.drag = None;
    }
    pub fn close(&mut self) {
        self.studio=None;
        self.plant_preview = planting::Preview::default();
        self.active = false;
        self.last = None;
        self.undo = None;
        self.panel.point = None;
        self.panel.polygons = false;
        self.panel.offset = 0;
        self.reset();
    }
    fn reset(&mut self) {
        self.confirming_delete = false;
        self.mode = Mode::Select;
        self.draft = Draft::default();
        self.dirty = false;
        self.panel.focus = 0;
        self.panel.browse = false;
        self.boundary = boundary::Boundary::default();
        self.note.clear();
    }
    fn select(&mut self, grass: &Grass, id: usize) {
        self.reset();
        match Draft::load(grass, id) {
            Ok(draft) => {
                self.panel.remember(&draft.plants);
                self.draft = draft;
            }
            Err(error) => self.note = error,
        }
    }
    fn undo_last(&mut self, live: &mut LiveScene) -> Result<(), String> {
        if self.dirty {
            self.cancel(live);
            return Ok(());
        }
        let history = self.undo.as_ref().ok_or("No changes to undo")?;
        live.restore_grass(history)?;
        self.undo = None;
        self.panel.point = None;
        self.panel.polygons = false;
        self.panel.offset = 0;
        self.reset();
        self.export(live);
        Ok(())
    }
    fn cancel(&mut self, live: &LiveScene) {
        if let (Some(grass), Some(i)) = (live.terrain_grass(), self.draft.id) {
            if i < grass.strokes().len() {
                self.select(grass, i);
                return;
            }
        }
        self.reset();
    }
    // Replace or remove the original entry in place. Later paint keeps
    // priority, and removing a zone exposes any layer underneath.
    fn edit_zone(
        live: &mut LiveScene,
        mut history: Value,
        i: usize,
        replacement: Option<Value>,
        raise: bool,
    ) -> Result<usize, String> {
        let Value::Object(fields) = &mut history else {
            return Err("Invalid paint history".into());
        };
        let Some((_, Value::Array(entries))) = fields.iter_mut().find(|(k, _)| k == "strokes")
        else {
            return Err("No zones".into());
        };
        let entry = entries.get_mut(i).ok_or("Pick the zone again")?;
        let mut id = i;
        if let Some(zone) = replacement {
            if raise {
                entries.remove(i);
                entries.push(zone);
                id = entries.len() - 1;
            } else {
                *entry = zone;
            }
        } else {
            entries.remove(i);
        }
        live.restore_grass(&history)?;
        Ok(id)
    }
    fn delete_zone(&mut self, live: &mut LiveScene) -> Result<(), String> {
        if !std::mem::take(&mut self.confirming_delete) || self.dirty {
            return Err("Apply or cancel changes first".into());
        }
        let id = self.draft.id.ok_or("Pick a zone first")?;
        let grass = live.terrain_grass().ok_or("No terrain")?;
        if id >= grass.strokes().len() || Draft::load(grass, id)? != self.draft {
            return Err("Zone changed. Pick it again.".into());
        }
        let old = grass.to_json();
        Self::edit_zone(live, old.clone(), id, None, false)?;
        self.undo = Some(old);
        self.reset();
        self.export(live);
        Ok(())
    }
    fn apply(&mut self, live: &mut LiveScene) -> Result<(), String> {
        if self.mode == Mode::Paint {
            return Ok(());
        }
        if self.mode == Mode::Draw && self.draft.polygon.len() < 3 {
            return Err("Place at least three corners".into());
        }
        let grass = live.terrain_grass().ok_or("No terrain")?;
        let old = grass.to_json();
        let (zone, added) = if self.draft.plant_layer {
            let (zone, added) = self.plant_preview.prepare(live, &self.draft)?;
            (zone.clone(), Some(added))
        } else {
            (self.draft.json(None, false)?, None)
        };
        let id = if let Some(i) = self.draft.id {
            let mut history = old.clone();
            if let Some(link) = &self.draft.link {
                link.update_template(grass, &mut history)?;
            }
            Self::edit_zone(live, history, i, Some(zone), self.draft.raise)?
        } else {
            let i = grass.strokes().len();
            live.paint_flora_json(&zone)?;
            i
        };
        self.undo = Some(old);
        self.mode = Mode::Select;
        self.draft = Draft::load(live.terrain_grass().ok_or("No terrain")?, id)?;
        self.panel.focus = 0;
        self.dirty = false;
        self.boundary = boundary::Boundary::default();
        self.export(live);
        if let Some(n) = added {
            self.note = format!("Added {n} plant sites. Save to keep.");
        }
        Ok(())
    }
    fn export(&mut self, live: &LiveScene) {
        let Some(grass) = live.terrain_grass() else {
            return;
        };
        let save = std::fs::create_dir_all(&self.out).and_then(|()| {
            let tmp = self.out.join("grass.json.tmp");
            std::fs::write(&tmp, genos_json::encode(&grass.to_json()))?;
            std::fs::rename(tmp, self.out.join("grass.json"))
        });
        self.note = match save {
            Ok(()) => "Applied  /  Save to keep changes".into(),
            Err(e) => format!("Copy failed: {e}"),
        };
    }
    pub fn update(
        &mut self,
        live: &mut LiveScene,
        p: &mut EditorInput,
        pic: Picture,
        enabled: bool,
    ) {
        let prev = std::mem::replace(&mut self.previous, p.buttons);
        self.panel.enabled = enabled;
        self.panel.has_templates = live
            .terrain_grass()
            .is_some_and(|g| g.template_names().next().is_some());
        self.boundary.lines.clear();
        if !p.buttons[0] && self.last.take().is_some() {
            // Keep one continuous patch across all stamps of a drag.
            if self.draft.link.is_some() {
                self.draft.stroke.seed = zone_seed(live.terrain_grass());
            }
            self.export(live);
        }
        if !enabled {
            if !self.active { self.update_plants(live); }
            return;
        }
        if self.active {
            if p.keys.contains(&EditorKey::Undo) {
                p.keys.retain(|k| *k != EditorKey::Undo);
                if self.confirming_delete {
                    self.confirming_delete = false;
                } else if let Err(e) = self.undo_last(live) {
                    self.note = e;
                }
            }
            if p.keys.contains(&EditorKey::Clear) {
                p.keys.retain(|k| *k != EditorKey::Clear);
                if self.confirming_delete {
                    self.confirming_delete = false;
                } else if self.boundary.popup.take().is_none() {
                    if self.panel.browse {
                        self.panel.browse = false;
                    } else {
                        self.cancel(live);
                    }
                }
            }
        }
        let menu = self.menu(live, p, prev);
        if !self.active {
            self.update_plants(live);
            return;
        }
        if !menu && p.y > 60. {
            if let Err(e) = self.on_ground(live, p, pic, prev) {
                self.note = e;
            }
            p.buttons[0] = false;
        }
        if !self.previous[0] {
            self.boundary.drag = None;
        }
        if self.mode == Mode::Select && self.draft.id.is_none() {
            if let Some(grass) = live.terrain_grass() {
                self.panel.scan(grass, pic);
            }
        }
        self.update_plants(live);
        self.outlines(live, pic);
    }
    pub fn take_frame(&mut self, live: &LiveScene, pic: Picture) -> Option<Vec3> {
        if !std::mem::take(&mut self.frame_zone) {
            return None;
        }
        let (center, radius) = if self.draft.polygon.is_empty() {
            (self.draft.stroke.center, self.draft.stroke.radius)
        } else {
            let points = &self.draft.polygon;
            let center = std::array::from_fn(|axis| {
                let values = points.iter().map(|p| p[axis]);
                values
                    .clone()
                    .fold(f32::MAX, f32::min)
                    .midpoint(values.fold(f32::MIN, f32::max))
            });
            let radius = points
                .iter()
                .map(|p| (p[0] - center[0]).hypot(p[1] - center[1]))
                .fold(0., f32::max);
            (center, radius)
        };
        let [x, z] = center;
        let Some(y) = live.survey_height(Vec3::new(x, pic.eye.y, z)) else {
            self.note = "Zone outside loaded terrain".into();
            return None;
        };
        // Centre the footprint in the space to the right of the inspector.
        let span = (pic.width - 386.).max(100.).min(pic.height);
        let height = (1.3 * radius * pic.height / (span * pic.view_tan.max(0.1))).max(7.);
        let shift = 386. * height * pic.view_tan / pic.height;
        Some(Vec3::new(
            x - shift,
            y + height,
            z + height / genos_scene::PITCH_LIMIT.tan(),
        ))
    }
    pub fn overlay(&mut self, out: &mut Vec<ScreenRect>, lines: &mut Vec<ScreenLine>, size: Point) {
        if !self.panel.enabled {
            return;
        }
        self.draw_menu(out, size);
        if self.active {
            self.draw_lines(lines);
        }
    }
}

pub(super) fn hit(ray: Ray, height: impl Fn(Vec3) -> Option<f32>) -> Option<Vec3> {
    let direction = ray.direction.normalize();
    let mut previous = None;
    for i in 0..=1024_u16 {
        let step = f32::from(i);
        let travel = step * 0.25 + (step - 256.).max(0.).powi(2) * 0.012;
        let mut p = ray.origin + direction * travel;
        let Some(y) = height(p) else {
            previous = None;
            continue;
        };
        if p.y > y {
            previous = Some(p);
        } else if let Some(mut above) = previous {
            for _ in 0..10 {
                let mid = above.lerp(p, 0.5);
                if mid.y > height(mid)? {
                    above = mid;
                } else {
                    p = mid;
                }
            }
            return Some(p);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ray_meets_a_slope_and_does_not_bridge_missing_ground() -> Result<(), &'static str> {
        let ray = Ray {
            origin: Vec3::Y * 3.,
            direction: Vec3::X - Vec3::Y,
        };
        let p = hit(ray, |p| Some(p.x * 0.5)).ok_or("missed slope")?;
        assert!((p - Vec3::new(2., 1., 0.)).length() < 0.001);
        assert!(hit(ray, |p| ((p.x - 2.).abs() > 0.3).then_some(p.x * 0.5)).is_none());
        Ok(())
    }
}

#[cfg(test)]
mod interaction;

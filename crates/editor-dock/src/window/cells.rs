use super::Editor;
use genos_gizmo::{Picture, Pixel, Ray, Stroke};
use genos_json::{array, float, int, object, Value};
use genos_scene::Vec3;
use std::collections::BTreeSet;

const MARK_LIMIT: usize = 4096;
const HIT_M: f32 = 400_000.;
const HIT_STEPS: u16 = 40960;
const EDGE_SAMPLES: u16 = 8;
const MARK: [f32; 3] = [1.0, 0.78, 0.2];

pub(super) mod groups;
use groups::Group;
pub(super) const DETAIL_M: f32 = 256.;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Grid {
    #[default]
    Regional,
    Detail,
}
type Indices = BTreeSet<[i32; 2]>;

#[derive(Default, Clone, PartialEq)]
pub(super) struct Marks {
    pub regional: Indices,
    pub detail: Indices,
}

fn covered(cell: [i32; 2], regional: &Indices, width: f32) -> bool {
    regional.iter().any(|coarse| {
        (0..2).all(|i| {
            let start = f64::from(cell[i]) * f64::from(DETAIL_M);
            let origin = f64::from(coarse[i]) * f64::from(width);
            start >= origin && start + f64::from(DETAIL_M) <= origin + f64::from(width)
        })
    })
}

impl Marks {
    pub fn len(&self) -> usize {
        self.regional.len() + self.detail.len()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    pub fn clear(&mut self) {
        *self = Self::default();
    }
    pub fn includes_mark(&self, selection: &Self, width: f32) -> bool {
        if selection.len() != 1 {
            return false;
        }
        if let Some(cell) = selection.detail.first() {
            return self.detail.contains(cell) || covered(*cell, &self.regional, width);
        }
        selection
            .regional
            .first()
            .is_some_and(|c| self.regional.contains(c))
            || self
                .detail
                .iter()
                .any(|c| covered(*c, &selection.regional, width))
    }

    fn toggle(&mut self, cell: [i32; 2], width: f32, detail: bool) -> Result<(), String> {
        let mut next = self.clone();
        if detail {
            if covered(cell, &next.regional, width) {
                return Err("Already covered by regional marks".into());
            }
            if !next.detail.remove(&cell) {
                next.detail.insert(cell);
            }
        } else if !next.regional.remove(&cell) {
            next.regional.insert(cell);
            next.detail
                .retain(|fine| !covered(*fine, &next.regional, width));
        }
        if next.len() > MARK_LIMIT {
            return Err("Cell marks are full".into());
        }
        *self = next;
        Ok(())
    }
}

fn indices(marked: &Indices) -> Value {
    array(
        marked
            .iter()
            .map(|[x, z]| array(vec![int(i64::from(*x)), int(i64::from(*z))]))
            .collect(),
    )
}

fn marked_json(cell_m: Option<f32>, marked: &Marks) -> Value {
    object([
        (
            "cell_m",
            cell_m.map_or(Value::Null, |m| float(f64::from(m))),
        ),
        ("cells", indices(&marked.regional)),
        ("detail_cell_m", float(f64::from(DETAIL_M))),
        ("detail_cells", indices(&marked.detail)),
    ])
}

fn hit(ray: Ray, height: &dyn Fn(Vec3) -> Option<f32>) -> Option<Vec3> {
    let direction = ray.direction.normalize();
    let step = HIT_M / f32::from(HIT_STEPS);
    let mut previous = None;
    for i in 0..=HIT_STEPS {
        let mut point = ray.origin + direction * (f32::from(i) * step);
        let Some(y) = height(point) else {
            previous = None;
            continue;
        };
        if point.y > y {
            previous = Some(point);
        } else if let Some(mut above) = previous {
            for _ in 0..12 {
                let mid = above.lerp(point, 0.5);
                if mid.y > height(mid)? {
                    above = mid;
                } else {
                    point = mid;
                }
            }
            return Some(point);
        }
    }
    None
}

fn spacing_m(cell_m: f32) -> f32 {
    cell_m / f32::from(genos_terrain::CELL_M)
}

impl Editor {
    /// Set the loaded terrain cell width, or None without terrain.
    pub fn set_terrain_cells(&mut self, cell_m: Option<f32>) {
        let next = cell_m.filter(|metres| metres.is_finite() && *metres > 0.);
        if self.workspace.cell_m != next {
            self.clear_marks();
            self.workspace.visible_groups.clear();
            self.workspace.grid = Grid::Regional;
        }
        self.workspace.cell_m = next;
    }

    /// True while the Cells panel is open.
    #[must_use]
    pub fn cells_open(&self) -> bool {
        self.workspace.surface == super::workspace::Surface::Cells
    }

    /// True when the author has marked at least one terrain cell.
    #[must_use]
    pub fn has_marked_cells(&self) -> bool {
        !self.workspace.marked.is_empty()
    }

    pub(super) fn marked_cells_json(&self) -> Value {
        let mut value = marked_json(self.workspace.cell_m, &self.workspace.marked);
        if let Value::Object(fields) = &mut value {
            fields.push((
                "matching_groups".into(),
                array(
                    self.workspace
                        .groups
                        .iter()
                        .filter(|(_, g)| {
                            Some(g.cell_m) == self.workspace.cell_m
                                && g.cells == self.workspace.marked
                        })
                        .map(|(name, _)| genos_json::string(name))
                        .collect(),
                ),
            ));
        }
        value
    }

    pub(super) fn cell_context(&self) -> Value {
        let mut value = self.marked_cells_json();
        if let Value::Object(fields) = &mut value {
            fields.push((
                "active_group".into(),
                self.workspace
                    .active_group
                    .as_ref()
                    .map_or(Value::Null, genos_json::string),
            ));
            fields.push((
                "visible_groups".into(),
                array(
                    self.workspace
                        .visible_groups
                        .keys()
                        .map(genos_json::string)
                        .collect(),
                ),
            ));
            fields.push((
                "cell_groups".into(),
                array(
                    self.workspace
                        .groups
                        .iter()
                        .filter(|(_, g)| {
                            Some(g.cell_m) == self.workspace.cell_m
                                && g.cells.includes_mark(&self.workspace.marked, g.cell_m)
                        })
                        .map(|(name, _)| genos_json::string(name))
                        .collect(),
                ),
            ));
            fields.push(("groups".into(), groups::describe(&self.workspace.groups)));
            fields.push((
                "grid".into(),
                genos_json::string(if self.workspace.grid == Grid::Detail {
                    "detail"
                } else {
                    "regional"
                }),
            ));
            if let Some(error) = &self.workspace.group_error {
                fields.push(("error".into(), genos_json::string(error)));
            }
        }
        value
    }

    fn group_path(&self) -> std::path::PathBuf {
        let mut file = String::new();
        for b in self.scene_name.bytes() {
            if b.is_ascii_alphanumeric() || b"-_".contains(&b) {
                file.push(char::from(b));
            } else {
                use std::fmt::Write;
                let _ = write!(file, "%{b:02X}");
            }
        }
        self.assets
            .root
            .join(".genos/cell-groups")
            .join(format!("{file}.json"))
    }

    pub(super) fn reload_groups(&mut self) {
        self.workspace.group_error = None;
        self.workspace.groups = groups::read(&self.group_path()).unwrap_or_else(|error| {
            self.workspace.group_error = Some(error);
            groups::Groups::new()
        });
        self.workspace.visible_groups.retain(|n, _| {
            self.workspace
                .groups
                .get(n)
                .is_some_and(|g| Some(g.cell_m) == self.workspace.cell_m)
        });
        if self
            .workspace
            .active_group
            .as_ref()
            .is_some_and(|name| !self.workspace.groups.contains_key(name))
        {
            self.workspace.active_group = None;
        }
    }

    pub(super) fn clear_marks(&mut self) {
        self.workspace.marked.clear();
        self.workspace.group_input = None;
        self.workspace.confirm_delete = None;
        self.workspace.active_group = None;
    }

    pub(super) fn group_action(
        &mut self,
        action: &str,
        name: &str,
        rename: Option<&str>,
    ) -> Result<(), String> {
        let cell_m = self.workspace.cell_m.ok_or("No terrain")?;
        if self.scene_name.is_empty() {
            return Err("No scene name".into());
        }
        if let Some(error) = &self.workspace.group_error {
            return Err(error.clone());
        }
        let name = name.trim();
        if matches!(action, "update" | "description" | "elevation")
            && self
                .workspace
                .groups
                .get(name)
                .is_some_and(|g| Some(g.cell_m) != self.workspace.cell_m)
        {
            return Err("Terrain cell size changed".into());
        }
        if matches!(action, "recall" | "show" | "hide") {
            let g = self
                .workspace
                .groups
                .get(name)
                .ok_or("Unknown cell group")?;
            if Some(g.cell_m) != self.workspace.cell_m {
                return Err("Terrain cell size changed".into());
            }
            match action {
                "show" => {
                    let visible = &mut self.workspace.visible_groups;
                    let slot = (0..visible.len())
                        .find(|i| !visible.values().any(|v| v == i))
                        .unwrap_or(visible.len());
                    visible.entry(name.into()).or_insert(slot);
                    return Ok(());
                }
                "hide" => {
                    self.workspace.visible_groups.remove(name);
                    return Ok(());
                }
                _ => {
                    self.workspace.marked = g.cells.clone();
                    if self.cells_open() && self.workspace.marked.len() == 1 {
                        self.workspace.scroll = 0;
                    }
                }
            }
        } else {
            let previous = if action == "save" {
                self.workspace
                    .active_group
                    .as_ref()
                    .and_then(|n| self.workspace.groups.get(n))
            } else {
                self.workspace.groups.get(name)
            };
            let group = Group {
                description: previous.map_or_else(String::new, |g| g.description.clone()),
                elevation_m: previous.and_then(|g| g.elevation_m),
                cell_m,
                cells: self.workspace.marked.clone(),
            };
            self.workspace.groups = groups::save(
                &self.group_path(),
                &self.workspace.groups,
                action,
                name,
                rename.map(str::trim),
                group,
            )?;
        }
        if action == "delete" {
            self.workspace.visible_groups.remove(name);
            if self.workspace.active_group.as_deref() == Some(name) {
                self.workspace.active_group = None;
            }
        } else if action == "rename" {
            if let Some(slot) = self.workspace.visible_groups.remove(name) {
                if let Some(new) = rename {
                    self.workspace
                        .visible_groups
                        .insert(new.trim().into(), slot);
                }
            }
            if self.workspace.active_group.as_deref() == Some(name) {
                self.workspace.active_group = rename.map(|n| n.trim().to_owned());
            }
        } else if matches!(action, "save" | "update" | "recall") {
            self.workspace.active_group = Some(name.to_owned());
        }
        self.workspace.group_input = None;
        self.workspace.confirm_delete = None;
        Ok(())
    }

    pub(super) fn drive_cells(&mut self, args: &Value) -> Result<(), String> {
        if let Some(action) = args.get("group") {
            return self.group_action(
                action.as_str().ok_or("expected group action")?,
                args.get("name")
                    .and_then(Value::as_str)
                    .ok_or("expected group name")?,
                args.get("to").and_then(Value::as_str),
            );
        }
        if let Some(grid) = args.get("grid") {
            self.workspace.grid = match grid.as_str() {
                Some("regional") => Grid::Regional,
                Some("detail") if self.workspace.cell_m.is_some_and(|m| m > DETAIL_M) => {
                    Grid::Detail
                }
                _ => return Err("Grid unavailable".into()),
            };
        }
        if args.get("clear").and_then(Value::as_bool) == Some(true) {
            self.clear_marks();
        }
        if let Some(mark) = args.get("mark") {
            self.toggle_cell(cell_pair(mark)?)?;
        }
        if let Some(at) = args.get("at") {
            let [x, z] = xz_pair(at)?;
            self.mark_world(x, z)?;
        }
        if args.get("mark").is_none() && args.get("at").is_none() && args.get("clear").is_none() {
            self.show_surface("cells")?;
        }
        Ok(())
    }

    pub(super) fn mark_cell_click(&mut self, x: f32, y: f32, height: &dyn Fn(Vec3) -> Option<f32>) {
        let ray = self.picture().ray(Pixel::new(x, y));
        let eye_y = ray.origin.y;
        let ground = |point: Vec3| height(Vec3::new(point.x, eye_y, point.z));
        let Some(point) = hit(ray, &ground) else {
            self.notify("No terrain");
            return;
        };
        if let Err(error) = self.mark_world(point.x, point.z) {
            self.notify(&error);
        }
    }

    fn mark_world(&mut self, x: f32, z: f32) -> Result<(), String> {
        let cell_m = self.workspace.cell_m.ok_or("no terrain cells")?;
        let cell_m = if self.workspace.grid == Grid::Detail {
            DETAIL_M
        } else {
            cell_m
        };
        self.toggle_cell(genos_terrain::cell_at(x, z, spacing_m(cell_m)))
    }

    fn toggle_cell(&mut self, cell: [i32; 2]) -> Result<(), String> {
        let width = self.workspace.cell_m.ok_or("no terrain cells")?;
        self.workspace
            .marked
            .toggle(cell, width, self.workspace.grid == Grid::Detail)?;
        if self.cells_open() && self.workspace.marked.len() == 1 {
            self.workspace.scroll = 0;
        }
        Ok(())
    }

    pub(super) fn cell_strokes(&self, height: &dyn Fn(Vec3) -> Option<f32>) -> Vec<Stroke> {
        let Some(cell_m) = self.workspace.cell_m else {
            return Vec::new();
        };
        if self.workspace.marked.is_empty() && self.workspace.visible_groups.is_empty() {
            return Vec::new();
        }
        let picture = self.picture();
        let eye_y = self.camera().eye().y;
        let ground = |point: Vec3| height(Vec3::new(point.x, eye_y, point.z));
        let mut strokes = Vec::new();
        let mut draw = |marks: &Marks, style: Outline| {
            for cell in &marks.regional {
                outline(&mut strokes, picture, *cell, cell_m, &ground, style);
            }
            for cell in &marks.detail {
                outline(&mut strokes, picture, *cell, DETAIL_M, &ground, style);
            }
        };
        draw(
            &self.workspace.marked,
            Outline {
                color: MARK,
                inset: 0.,
            },
        );
        for (i, (name, slot)) in self.workspace.visible_groups.iter().enumerate() {
            if let Some(group) = self.workspace.groups.get(name) {
                let count = self.workspace.visible_groups.len();
                let inset =
                    (crate::widgets::px(i) + 1.) * (0.44 / crate::widgets::px(count)).min(0.065);
                draw(
                    &group.cells,
                    Outline {
                        color: group_color(*slot),
                        inset,
                    },
                );
            }
        }
        strokes
    }
}

fn cell_pair(value: &Value) -> Result<[i32; 2], String> {
    let pair = value.as_array().ok_or("mark needs [x, z] cell indices")?;
    let x = pair
        .first()
        .and_then(Value::as_i64)
        .and_then(|n| i32::try_from(n).ok())
        .ok_or("mark needs [x, z] cell indices")?;
    let z = pair
        .get(1)
        .and_then(Value::as_i64)
        .and_then(|n| i32::try_from(n).ok())
        .ok_or("mark needs [x, z] cell indices")?;
    Ok([x, z])
}

fn xz_pair(value: &Value) -> Result<[f32; 2], String> {
    let pair = value.as_array().ok_or("at needs [x, z] world metres")?;
    let read = |i: usize| {
        pair.get(i)
            .and_then(Value::as_f64)
            .ok_or_else(|| "at needs [x, z] world metres".to_string())
            .and_then(super::px)
    };
    Ok([read(0)?, read(1)?])
}

pub(super) fn group_color(i: usize) -> [f32; 3] {
    const PALETTE: [[f32; 3]; 8] = [
        [0.08, 0.85, 1.],
        [1., 0.26, 0.53],
        [0.47, 1., 0.15],
        [0.75, 0.45, 1.],
        [1., 0.55, 0.12],
        [0.2, 1., 0.68],
        [1., 0.9, 1.],
        [0.15, 0.42, 1.],
    ];
    PALETTE[i % PALETTE.len()]
}

#[derive(Clone, Copy)]
struct Outline {
    color: [f32; 3],
    inset: f32,
}

fn outline(
    strokes: &mut Vec<Stroke>,
    picture: Picture,
    cell: [i32; 2],
    cell_m: f32,
    height: &dyn Fn(Vec3) -> Option<f32>,
    style: Outline,
) {
    let [x0, z0] = genos_terrain::cell_origin_m(cell, spacing_m(cell_m));
    let margin = cell_m * style.inset;
    let (x0, z0, cell_m) = (x0 + margin, z0 + margin, cell_m - 2. * margin);
    let corners = [
        [x0, z0],
        [x0 + cell_m, z0],
        [x0 + cell_m, z0 + cell_m],
        [x0, z0 + cell_m],
    ];
    for edge in 0..4 {
        let from = corners[edge];
        let to = corners[(edge + 1) % 4];
        let mut prev: Option<[f32; 2]> = None;
        let steps = if picture.parallel_half > cell_m * 8. {
            1
        } else {
            EDGE_SAMPLES
        };
        for sample in 0..=steps {
            let along = f32::from(sample) / f32::from(steps);
            let world_x = from[0] + (to[0] - from[0]) * along;
            let world_z = from[1] + (to[1] - from[1]) * along;
            let ground_y = height(Vec3::new(world_x, 0., world_z)).unwrap_or(0.);
            let Some(pixel) = picture.project(Vec3::new(world_x, ground_y, world_z)) else {
                prev = None;
                continue;
            };
            if let Some(from) = prev {
                if (from[0] < -2. && pixel.x < -2.)
                    || (from[1] < -2. && pixel.y < -2.)
                    || (from[0] > picture.width + 2. && pixel.x > picture.width + 2.)
                    || (from[1] > picture.height + 2. && pixel.y > picture.height + 2.)
                {
                    prev = Some([pixel.x, pixel.y]);
                    continue;
                }
                strokes.push(Stroke {
                    a: from,
                    b: [pixel.x, pixel.y],
                    width: 2.0,
                    color: style.color,
                });
            }
            prev = Some([pixel.x, pixel.y]);
        }
    }
}

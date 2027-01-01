use super::{workspace::CellTask, Editor};
use genos_gizmo::{Pixel, Ray};
use genos_json::{array, float, int, object, Value};
use genos_scene::{
    curvature::{drop_m, RADIUS_M},
    Vec3,
};
use std::collections::{BTreeMap, BTreeSet};

const MARK_LIMIT: usize = 4096;
const HIT_M: f32 = 400_000.;
const HIT_STEPS: u16 = 40960;
mod layers;
mod outlines;
const MARK: [f32; 3] = [1.0, 0.78, 0.2];

pub(super) mod groups;
use groups::Group;
pub(super) const DETAIL_M: f32 = 256.;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Grid {
    #[default]
    Regional,
    Detail,
    Fine(u16),
}

pub(super) const FINE_SIZES: [u16; 4] = [128, 64, 32, 16];

impl Grid {
    pub fn metres(self, width: f32) -> f32 {
        match self {
            Self::Regional => width,
            Self::Detail => DETAIL_M,
            Self::Fine(size) => f32::from(size),
        }
    }
}
type Indices = BTreeSet<[i32; 2]>;

#[derive(Default, Clone, PartialEq)]
pub(super) struct Marks {
    pub regional: Indices,
    pub detail: Indices,
    pub fine: BTreeMap<u16, Indices>,
}

fn covered(cell: [i32; 2], regional: &Indices, width: f32) -> bool {
    covered_at(cell, 256, regional, width)
}

fn covered_at(cell: [i32; 2], size: u16, regional: &Indices, width: f32) -> bool {
    regional.iter().any(|coarse| {
        (0..2).all(|i| {
            let start = f64::from(cell[i]) * f64::from(size);
            let origin = f64::from(coarse[i]) * f64::from(width);
            start >= origin && start + f64::from(size) <= origin + f64::from(width)
        })
    })
}

impl Marks {
    pub fn len(&self) -> usize {
        self.regional.len()
            + self.detail.len()
            + self.fine.values().map(Indices::len).sum::<usize>()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    pub fn clear(&mut self) {
        *self = Self::default();
    }
    pub fn local_cells(&self) -> impl Iterator<Item = (u16, [i32; 2])> + '_ {
        self.detail.iter().map(|c| (256, *c)).chain(
            self.fine
                .iter()
                .flat_map(|(&size, set)| set.iter().map(move |c| (size, *c))),
        )
    }

    pub fn contains_at(&self, cell: [i32; 2], size: u16, width: f32) -> bool {
        covered_at(cell, size, &self.regional, width)
            || self.detail.contains(&ancestor(cell, size, 256))
            || self
                .fine
                .range(size..)
                .any(|(&m, set)| set.contains(&ancestor(cell, size, m)))
    }

    fn intersects_local(&self, cell: [i32; 2], size: u16, width: f32) -> bool {
        self.contains_at(cell, size, width)
            || self
                .fine
                .range(..size)
                .any(|(&m, set)| set.iter().any(|&c| ancestor(c, m, size) == cell))
    }

    pub fn includes_mark(&self, selection: &Self, width: f32) -> bool {
        if selection.len() != 1 {
            return false;
        }
        if let Some((size, c)) = selection.local_cells().next() {
            return self.intersects_local(c, size, width);
        }
        selection
            .regional
            .first()
            .is_some_and(|c| self.regional.contains(c))
            || self
                .local_cells()
                .any(|(size, c)| covered_at(c, size, &selection.regional, width))
    }

    pub(super) fn insert_local(&mut self, size: u16, cell: [i32; 2]) {
        if size == 256 {
            self.detail.insert(cell);
        } else {
            self.fine.entry(size).or_default().insert(cell);
        }
    }

    pub fn toggle(&mut self, cell: [i32; 2], width: f32, grid: Grid) -> Result<(), String> {
        let mut next = self.clone();
        if grid == Grid::Regional {
            if !next.regional.remove(&cell) {
                next.regional.insert(cell);
                next.detail
                    .retain(|fine| !covered(*fine, &next.regional, width));
                for (&size, set) in &mut next.fine {
                    set.retain(|c| !covered_at(*c, size, &next.regional, width));
                }
            }
        } else {
            let size = if let Grid::Fine(size) = grid {
                size
            } else {
                256
            };
            let removed = if size == 256 {
                next.detail.remove(&cell)
            } else {
                next.fine
                    .get_mut(&size)
                    .is_some_and(|set| set.remove(&cell))
            };
            if !removed {
                if next.contains_at(cell, size, width) {
                    return Err("Already covered by larger marks".into());
                }
                for (&m, set) in next.fine.range_mut(..size) {
                    set.retain(|&c| ancestor(c, m, size) != cell);
                }
                next.insert_local(size, cell);
            }
        }
        next.fine.retain(|_, set| !set.is_empty());
        if next.len() > MARK_LIMIT {
            return Err("Cell marks are full".into());
        }
        *self = next;
        Ok(())
    }
}

// Aligned powers of two. Euclidean division keeps cells west and north of zero aligned.
fn ancestor(cell: [i32; 2], size: u16, outer: u16) -> [i32; 2] {
    cell.map(|i| i.div_euclid(i32::from(outer / size)))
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
    let mut result = object([
        (
            "cell_m",
            cell_m.map_or(Value::Null, |m| float(f64::from(m))),
        ),
        ("cells", indices(&marked.regional)),
        ("detail_cell_m", float(f64::from(DETAIL_M))),
        ("detail_cells", indices(&marked.detail)),
    ]);
    if let Value::Object(fields) = &mut result {
        if !marked.fine.is_empty() {
            fields.push((
                "planning".into(),
                array(
                    marked
                        .fine
                        .iter()
                        .rev()
                        .map(|(&size, set)| {
                            object([("cell_m", int(i64::from(size))), ("cells", indices(set))])
                        })
                        .collect(),
                ),
            ));
        }
    }
    result
}

fn curved_height(eye: Vec3, p: Vec3, height: &dyn Fn(Vec3) -> Option<f32>) -> Option<f32> {
    let y = height(Vec3::new(p.x, eye.y, p.z))?;
    Some(y - drop_m(p.x - eye.x, p.z - eye.z))
}

// Intersect the visible side of the sea-level sphere. Use the conjugate
// form of the near root to retain precision when standing near sea level.
fn sea_crossing(ray: Ray) -> Option<Vec3> {
    if ray.origin.y < 0. || ray.direction.y >= 0. {
        return None;
    }
    let direction = ray.direction.normalize();
    let altitude = f64::from(ray.origin.y);
    let radius = f64::from(RADIUS_M);
    let b = -(radius + altitude) * f64::from(direction.y);
    let c = altitude * (2. * radius + altitude);
    let discriminant = b * b - c;
    if discriminant < 0. {
        return None;
    }
    let distance = crate::window::px(c / (b + discriminant.sqrt())).ok()?;
    (distance <= HIT_M).then(|| ray.origin + direction * distance)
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
            self.workspace.world_grid = super::workspace::WorldGrid::default();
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
                "layers".into(),
                self.selection_layers(&self.workspace.marked),
            ));
            fields.push((
                "grid_m".into(),
                self.workspace.cell_m.map_or(Value::Null, |w| {
                    float(f64::from(self.workspace.grid.metres(w)))
                }),
            ));
            fields.push(("group_view".into(), self.group_view()));
            fields.push(("view".into(), self.view_json()));
            fields.push((
                "show_grid".into(),
                genos_json::bool(self.workspace.world_grid.shown),
            ));
            fields.push((
                "note_mode".into(),
                genos_json::bool(self.workspace.note_mode()),
            ));
            fields.push((
                "pending_parent".into(),
                self.workspace
                    .pending_parent()
                    .map_or(Value::Null, genos_json::string),
            ));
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
                genos_json::string(match self.workspace.grid {
                    Grid::Regional => "regional",
                    Grid::Detail => "detail",
                    Grid::Fine(_) => "planning",
                }),
            ));
            if let Some(error) = &self.workspace.group_error {
                fields.push(("error".into(), genos_json::string(error)));
            }
        }
        value
    }

    /// Location of this scene's editor annotations.
    #[must_use]
    pub fn cell_group_path(&self) -> std::path::PathBuf {
        Self::group_file(&self.assets.root, &self.scene_name)
    }

    fn group_file(root: &std::path::Path, scene: &str) -> std::path::PathBuf {
        let mut file = String::new();
        for b in scene.bytes() {
            if b.is_ascii_alphanumeric() || b"-_".contains(&b) {
                file.push(char::from(b));
            } else {
                use std::fmt::Write;
                let _ = write!(file, "%{b:02X}");
            }
        }
        root.join(".genos/cell-groups").join(format!("{file}.json"))
    }

    /// Load a saved plan for a project worker without opening a scene window.
    /// # Errors
    /// Reject missing, linked or invalid group files.
    pub fn saved_cell_plan(
        root: &std::path::Path,
        scene: &str,
    ) -> Result<(std::path::PathBuf, Value), String> {
        let path = Self::group_file(root, scene);
        if scene.is_empty() || path.canonicalize().as_ref().ok() != Some(&path) || !path.is_file() {
            return Err("Expected a scene name with existing cell groups in this checkout".into());
        }
        Ok((path.clone(), groups::describe(&groups::read(&path)?)))
    }

    /// Check or commit an additive plan against the same snapshot used for preview.
    /// # Errors
    /// Reject stale snapshots, conflicting annotations and invalid subdivisions.
    pub fn plan_cells(
        path: &std::path::Path,
        changes: &Value,
        apply: bool,
        expected: &str,
    ) -> Result<Value, String> {
        groups::plan(path, changes, apply, Some(expected))
    }

    /// Accept new groups and notes without changing marks or replacing unsaved edits.
    pub fn refresh_cell_groups(&mut self) {
        let fresh = match groups::read(&self.cell_group_path()) {
            Ok(g) => g,
            Err(e) => {
                self.workspace.group_error = Some(e);
                return;
            }
        };
        let ws = &mut self.workspace;
        if fresh == ws.groups {
            return;
        }
        if ws.group_input.is_some()
            || ws.groups.iter().any(|(name, old)| {
                fresh.get(name).is_none_or(|g| {
                    g.cells != old.cells
                        || g.parent != old.parent
                        || g.description != old.description
                        || g.elevation_m != old.elevation_m
                        || old.notes.iter().any(|(k, v)| g.notes.get(k) != Some(v))
                })
            })
        {
            self.notify("Groups changed. Reopen Cells to refresh");
            return;
        }
        ws.groups = fresh;
        ws.group_error = None;
        self.notify("Updated cell groups");
    }

    pub(super) fn reload_groups(&mut self) {
        self.workspace.group_error = None;
        self.workspace.groups = groups::read(&self.cell_group_path()).unwrap_or_else(|error| {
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
            self.workspace.cell_task = CellTask::Mark;
        }
    }

    pub(super) fn clear_marks(&mut self) {
        self.workspace.marked.clear();
        self.workspace.cell_task = CellTask::Mark;
        self.workspace.group_input = None;
        self.workspace.confirm_delete = None;
        self.workspace.active_group = None;
    }

    fn prepare_group(
        &self,
        action: &str,
        name: &str,
        text: Option<&str>,
        cell_m: f32,
    ) -> Result<Group, String> {
        let ws = &self.workspace;
        if action == "save" {
            let previous = ws.active_group.as_ref().and_then(|n| ws.groups.get(n));
            return Ok(Group {
                parent: ws.pending_parent().cloned(),
                notes: std::collections::BTreeMap::new(),
                description: previous.map_or_else(String::new, |g| g.description.clone()),
                elevation_m: previous.and_then(|g| g.elevation_m),
                cell_m,
                cells: ws.marked.clone(),
            });
        }
        let mut group = ws.groups.get(name).ok_or("Unknown cell group")?.clone();
        if action == "note" {
            let (size, target) = ws
                .marked
                .local_cells()
                .next()
                .filter(|_| ws.marked.len() == 1)
                .ok_or("Select one detail or planning cell")?;
            group.set_note(size, target, text.ok_or("Missing cell note")?.trim())?;
        } else if action == "update" {
            group.cells = ws.marked.clone();
        }
        Ok(group)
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
        if action == "delete" && self.workspace.confirm_delete.take().as_deref() != Some(name) {
            return Err("Confirm deletion of this group first".into());
        }
        if matches!(
            action,
            "update" | "description" | "elevation" | "parent" | "note"
        ) && self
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
            let group = self.prepare_group(action, name, rename, cell_m)?;
            self.workspace.groups = groups::save(
                &self.cell_group_path(),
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
                self.clear_marks();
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
            self.workspace.cell_task = CellTask::Browse;
            self.workspace.scroll = 0;
        }
        self.workspace.group_input = None;
        self.workspace.confirm_delete = None;
        Ok(())
    }

    pub(super) fn drive_cells(&mut self, args: &Value) -> Result<(), String> {
        if let Some(show) = args.get("show_grid") {
            self.workspace.world_grid.shown =
                show.as_bool().ok_or("show_grid needs true or false")?;
        }
        if let Some(action) = args.get("group") {
            if action.as_str() == Some("delete") {
                self.workspace.confirm_delete = None;
                if args.get("confirm").and_then(Value::as_bool) != Some(true) {
                    return Err("Deleting a group requires confirm: true".into());
                }
                self.workspace.confirm_delete =
                    args.get("name").and_then(Value::as_str).map(str::to_owned);
            }
            return self.group_action(
                action.as_str().ok_or("expected group action")?,
                args.get("name")
                    .and_then(Value::as_str)
                    .ok_or("expected group name")?,
                args.get("to").and_then(Value::as_str),
            );
        }
        if let Some(grid) = args.get("grid") {
            if self.workspace.note_mode() {
                self.clear_marks();
            }
            self.workspace.grid = match grid.as_str() {
                Some("regional") => Grid::Regional,
                Some("detail") if self.workspace.cell_m.is_some_and(|m| m > DETAIL_M) => {
                    Grid::Detail
                }
                _ => Grid::Fine(
                    grid.as_i64()
                        .and_then(|m| u16::try_from(m).ok())
                        .filter(|m| {
                            FINE_SIZES.contains(m)
                                && self.workspace.cell_m.is_some_and(|w| w >= DETAIL_M)
                        })
                        .ok_or("Grid unavailable")?,
                ),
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

    fn grid_point(&self, ray: Ray) -> Option<[f32; 2]> {
        let p = sea_crossing(ray)?;
        let cell = genos_terrain::cell_at(p.x, p.z, spacing_m(self.workspace.cell_m?));
        self.workspace
            .world_grid
            .bounds
            .iter()
            .any(|(origin, count)| {
                (0..2).all(|i| cell[i] >= origin[i] && cell[i].abs_diff(origin[i]) < count[i])
            })
            .then_some([p.x, p.z])
    }

    pub(super) fn mark_cell_click(&mut self, x: f32, y: f32, height: &dyn Fn(Vec3) -> Option<f32>) {
        if self.workspace.browsing_group() {
            self.notify("Choose Edit cells or New subgroup to mark ground");
            return;
        }
        let ray = self.picture().ray(Pixel::new(x, y));
        let ground = |point: Vec3| curved_height(ray.origin, point, height);
        let result = if let Some(point) = hit(ray, &ground) {
            self.mark_world(point.x, point.z)
        } else if let Some([x, z]) = self.grid_point(ray).filter(|_| {
            self.workspace.world_grid.shown
                || matches!(self.workspace.grid, Grid::Fine(_))
                || self.workspace.focus_group().is_some()
                || !self.workspace.visible_groups.is_empty()
        }) {
            self.mark_world(x, z)
                .map(|()| self.notify("Used the distant grid at sea level"))
        } else {
            Err("No terrain".into())
        };
        if let Err(error) = result {
            self.notify(&error);
        }
    }

    fn mark_world(&mut self, x: f32, z: f32) -> Result<(), String> {
        let cell_m = self.workspace.cell_m.ok_or("no terrain cells")?;
        let cell_m = self.workspace.grid.metres(cell_m);
        self.toggle_cell(genos_terrain::cell_at(x, z, spacing_m(cell_m)))
    }

    fn toggle_cell(&mut self, cell: [i32; 2]) -> Result<(), String> {
        self.workspace.confirm_delete = None;
        if self.workspace.note_mode() {
            return self.pick_note(cell);
        }
        let width = self.workspace.cell_m.ok_or("no terrain cells")?;
        let grid = self.workspace.grid;
        if let Some(owner) = self.workspace.pending_parent().or_else(|| {
            self.workspace
                .active_group
                .as_ref()
                .and_then(|name| self.workspace.groups.get(name)?.parent.as_ref())
        }) {
            let parent = self
                .workspace
                .groups
                .get(owner)
                .ok_or("Parent no longer exists")?;
            if !match grid {
                Grid::Regional => parent.cells.regional.contains(&cell),
                Grid::Detail => parent.contains_detail(cell),
                Grid::Fine(m) => parent.cells.contains_at(cell, m, width),
            } {
                return Err(format!("Choose a cell inside {owner}"));
            }
        }
        self.workspace.marked.toggle(cell, width, grid)?;
        if self.workspace.browsing_group() {
            self.workspace.cell_task = CellTask::Mark;
        }
        if self.cells_open() && self.workspace.marked.len() == 1 {
            self.workspace.scroll = 0;
        }
        Ok(())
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

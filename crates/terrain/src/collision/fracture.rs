mod snapshot;
mod wear;

use super::{Hull, Mat4, Obstacles, Piece, Triangle, Vec3};
use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Range,
    sync::PoisonError,
};

#[cfg(test)]
mod tests;

#[derive(Clone, Copy)]
pub struct Strike {
    pub point: Vec3,
    pub normal: Vec3,
    pub hull: Hull,
    pub closing: f32,
    pub load: Option<Load>,
    pub energy_kj: f32,
    pub resistance_kj: f32,
    pub collapse_after: usize,
}

/// Work from a distinct impact or steady pressure from a solved contact.
#[derive(Clone, Copy)]
pub struct Load {
    pub material: super::Strength,
    pub dt: f32,
    pub force_n: f32,
    pub impact_kj: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Fracture {
    pub cost_kj: f32,
    pub released: usize,
}

fn parent(name: &str) -> Option<String> {
    let (prefix, suffix) = name.strip_suffix(".shard")?.rsplit_once('~')?;
    let (_, role) = suffix.split_once('.')?;
    Some(format!("{prefix}.{role}.solid"))
}

pub(super) fn source_names(model: &genos_load::GltfScene) -> BTreeSet<String> {
    model
        .instances
        .iter()
        .filter_map(|inst| parent(inst.node_name.as_deref()?))
        .collect()
}

#[derive(Default, Debug)]
pub(super) struct Panels {
    cells: Vec<Cell>,
    ids: BTreeMap<String, usize>,
    groups: BTreeMap<(String, String), Vec<usize>>,
}

#[derive(Debug)]
struct Cell {
    triangles: Range<usize>,
    corners: Vec<Vec3>,
    radius: f32,
    hull: Hull,
    volume: f32,
    edges: Vec<(usize, f32)>,
}

impl Panels {
    pub(super) fn register(
        &mut self,
        name: &str,
        triangles: Range<usize>,
        faces: &[Triangle],
        mesh: &genos_load::GltfMesh,
    ) -> Option<Piece> {
        let part = Piece::from_node(&parent(name)?)?;
        let id = self.cells.len();
        let count = mesh.primitives.first()?.indices.len() / 3;
        let masonry = faces.get(..count)?;
        let mut cell = Cell::new(triangles, masonry)?;
        let group = self
            .groups
            .entry((part.structure.clone(), part.piece.clone()))
            .or_default();
        for &other in group.iter() {
            let neighbor = &mut self.cells[other];
            let reach = cell.radius + neighbor.radius;
            if (cell.hull.center - neighbor.hull.center).length_squared() > reach * reach {
                continue;
            }
            let area = neighbor.shared_area(masonry);
            if area > 0. {
                cell.edges.push((other, area));
                neighbor.edges.push((id, area));
            }
        }
        self.ids.insert(name.to_owned(), id);
        group.push(id);
        self.cells.push(cell);
        Some(part)
    }
}

impl Cell {
    fn new(triangles: Range<usize>, faces: &[Triangle]) -> Option<Self> {
        let origin = faces.first()?.points[0];
        let mut corners = Vec::new();
        let mut normal = Vec3::ZERO;
        let mut volume = 0.;
        for face in faces {
            for p in face.points {
                if !corners.contains(&p) {
                    corners.push(p);
                }
            }
            let [a, b, c] = face.points.map(|v| v - origin);
            let n = (b - a).cross(c - a);
            if n.y.abs() < 0.01 && n.length_squared() > normal.length_squared() {
                normal = n;
            }
            volume += a.dot(b.cross(c)) / 6.;
        }
        normal.y = 0.;
        let z = normal.normalize();
        let x = Vec3::Y.cross(z);
        let mut hull = Hull {
            center: origin,
            axes: [x, Vec3::Y, z],
        };
        for axis in &mut hull.axes {
            let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
            for &point in &corners {
                let c = (point - origin).dot(*axis);
                lo = lo.min(c);
                hi = hi.max(c);
            }
            hull.center += *axis * f32::midpoint(lo, hi);
            // Oversized hulls on thin strips overlap their fixed neighbours
            // and eject the body sideways during contact correction.
            *axis = *axis * (0.5 * (hi - lo)).max(0.005);
        }
        Some(Self {
            triangles,
            radius: corners.iter().map(|&p| (p - hull.center).length()).fold(0., f32::max) + 0.001,
            corners,
            hull,
            volume: volume.abs(),
            edges: vec![],
        })
    }

    fn shared_area(&self, faces: &[Triangle]) -> f32 {
        faces
            .iter()
            .filter(|face| face.points.iter().all(|p| self.corners.contains(p)))
            .map(|face| {
                let [a, b, c] = face.points;
                0.5 * (b - a).cross(c - a).length()
            })
            .sum()
    }
}

impl Obstacles {
    #[must_use]
    pub fn fragment_id(&self, name: &str) -> Option<usize> {
        if let Some((base, part)) = name
            .rsplit_once('~')
            .filter(|(s, _)| s.starts_with("loose."))
        {
            return self
                .rubble
                .read()
                .unwrap_or_else(PoisonError::into_inner)
                .loose_id(base)?
                .checked_add(part.parse().ok()?);
        }
        self.fracture.ids.get(name).copied()
    }

    #[must_use]
    pub fn fragment_pose(&self, id: usize) -> Option<Mat4> {
        self.rubble
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .pose(id)
    }

    /// Fragment id, first collision face and centre before detachment.
    #[must_use]
    pub fn detached_fragments(&self) -> Vec<(usize, usize, Vec3)> {
        self.read_damage().detached.iter().map(|&id| {
            let cell = &self.fracture.cells[id];
            (id, cell.triangles.start, cell.hull.center)
        }).collect()
    }

    #[must_use]
    pub fn rubble_stats(&self) -> (usize, usize, f32) {
        self.rubble
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .stats()
    }

    #[must_use]
    pub fn loose_stats(&self) -> (usize, usize, usize) {
        self.rubble
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .loose_stats()
    }

    #[must_use]
    pub fn has_fragments(&self, structure: &str) -> bool {
        self.read_damage()
            .structures
            .get(structure)
            .is_some_and(|s| !s.split.is_empty())
    }

    pub fn step_with_body(
        &self,
        dt: f32,
        ground: &dyn Fn(Vec3) -> Option<f32>,
        hull: Hull,
        body: &mut genos_physics::Body,
        reactions: &[(Vec3, Vec3)],
    ) {
        let mut rubble = self.rubble.write().unwrap_or_else(PoisonError::into_inner);
        for &(point, impulse) in reactions {
            rubble.apply_support_impulse(point, impulse);
        }
        rubble.step_with_body(dt, ground, hull, body);
    }

    pub fn step_rubble(
        &self,
        dt: f32,
        ground: &dyn Fn(Vec3) -> Option<f32>,
        vehicle: Option<(Hull, Vec3, f32)>,
    ) -> Vec3 {
        self.rubble
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .step(dt, ground, vehicle)
    }

    #[must_use]
    pub fn rubble_height(&self, at: Vec3, hub_y: f32) -> Option<f32> {
        self.rubble
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .height_below(at, hub_y)
    }

    #[must_use]
    pub fn split_panel(&self, structure: &str, piece: &str) -> bool {
        self.read_damage()
            .structures
            .get(structure)
            .is_some_and(|group| group.split.contains(piece))
    }
}

impl Cell {
    fn weight(&self) -> f32 {
        self.volume.max(0.01)
    }

    fn strength(&self, detached: &BTreeSet<usize>) -> f32 {
        let seam: f32 = self
            .edges
            .iter()
            .filter(|(id, _)| !detached.contains(id))
            .map(|(_, area)| area)
            .sum();
        (0.52 + 0.35 * seam + 0.48 * self.weight()).clamp(0.5, 1.35)
    }

    fn stress(&self, strike: &Strike) -> f32 {
        // Project the loaded face onto the panel. The first triangle hit
        // can be at a corner of the face, far from the pressure centre.
        let normal = strike.normal;
        let footprint =
            strike.hull.center + normal * (strike.point - strike.hull.center).dot(normal);
        let rel = self.hull.center - footprint;
        let mut strain = 0.;
        for axis in strike.hull.axes {
            let dir = axis.normalize();
            let range = if dir.dot(strike.normal).abs() > 0.7 {
                0.38
            } else {
                axis.length()
            };
            let lever = rel.dot(dir).abs() - 0.8 * self.hull.radius(dir);
            strain += (lever.max(0.) / (range + 0.12)).powi(2);
        }
        // The loaded footprint concentrates force locally. Stress drops
        // rapidly outside it, while lost bonds weaken adjoining cells.
        let load = (strike.energy_kj / strike.resistance_kj).sqrt();
        2.4 * load / (1. + 0.39 * strain * strain)
    }

    fn release(&self, id: usize, rubble: &mut super::debris::Rubble, velocity: Vec3, density: f32) {
        let [x, y, z] = self.hull.axes;
        let half = Vec3::new(x.length() * 0.72, y.length() * 0.75, z.length() * 0.9);
        rubble.spawn_rotated(
            id,
            self.hull.center,
            half,
            velocity,
            self.volume.max(0.001) * density,
            z.x.atan2(z.z),
        );
    }
}

impl Panels {
    fn break_cells(
        &self,
        hit: usize,
        strike: &Strike,
        detached: &BTreeSet<usize>,
    ) -> BTreeSet<usize> {
        let mut broken = BTreeSet::new();
        let mut stack = vec![hit];
        while let Some(id) = stack.pop() {
            if detached.contains(&id) || broken.contains(&id) {
                continue;
            }
            let cell = &self.cells[id];
            let pressure = cell.stress(strike);
            if id != hit && pressure < cell.strength(detached) {
                continue;
            }
            broken.insert(id);
            stack.extend(cell.edges.iter().map(|&(next, _)| next));
        }
        broken
    }

    fn release_islands(
        &self,
        group: &[usize],
        detached: &BTreeSet<usize>,
        broken: &BTreeSet<usize>,
    ) -> Vec<usize> {
        let base = |id: usize| {
            let h = self.cells[id].hull;
            h.center.y - h.axes[1].length()
        };
        let bottom = group.iter().copied().map(base).fold(f32::INFINITY, f32::min);
        let neighbors = |id: usize| self.cells[id].edges.iter().map(|&(next, _)| next);
        // Only components bordering the new cut can lose a path to the footing.
        let mut visited = BTreeSet::new();
        let mut stack = Vec::new();
        let mut component = Vec::new();
        let mut loose = Vec::new();
        for start in broken.iter().copied().flat_map(neighbors) {
            stack.push(start);
            while let Some(id) = stack.pop() {
                if detached.contains(&id) || broken.contains(&id) || !visited.insert(id) {
                    continue;
                }
                component.push(id);
                stack.extend(neighbors(id));
            }
            if component.iter().any(|&id| base(id) < bottom + 0.05) {
                component.clear();
            } else {
                loose.append(&mut component);
            }
        }
        loose
    }
}

impl Obstacles {
    /// Transfer a contact into the local bond network. A legacy panel
    /// without fracture geometry retains its single break threshold.
    #[must_use]
    pub fn fracture(&self, triangle: usize, strike: Strike) -> Option<Fracture> {
        self.resolve_fracture(triangle, strike, false, 0.)
    }

    /// Suppress rigid debris for released cells within the contact core.
    /// The caller owns the radius and any transient particle effects.
    #[must_use]
    pub fn fracture_with_dust(&self, triangle: usize, strike: Strike, radius: f32) -> Option<Fracture> {
        self.resolve_fracture(triangle, strike, false, radius)
    }

    #[must_use]
    pub fn pulverized(&self, id: usize) -> bool {
        self.read_damage().pulverized.contains(&id)
    }

    /// First collision face and original centre for each pulverized cell.
    #[must_use]
    pub fn dust_cells(&self) -> Vec<(usize, Vec3)> {
        self.read_damage().pulverized.iter().map(|&id| {
            let cell = &self.fracture.cells[id];
            (cell.triangles.start, cell.hull.center)
        }).collect()
    }

    fn resolve_fracture(&self, triangle: usize, strike: Strike, local: bool, radius: f32) -> Option<Fracture> {
        let part = self.piece(triangle)?;
        let key = (part.structure.clone(), part.piece.clone());
        let cost = strike.resistance_kj;
        if !(cost > 0. && strike.energy_kj > 0. && strike.collapse_after > 0) {
            return None;
        }
        let fatigued = self.failed(triangle, &key, strike.load)?;
        let Some(group) = self.fracture.groups.get(&key) else {
            return ((fatigued || strike.energy_kj >= 1.5 * cost)
                && self.destroy_piece(triangle, strike.collapse_after))
            .then_some(Fracture {
                cost_kj: cost.min(strike.energy_kj / 1.5),
                released: 0,
            });
        };
        let cells = &self.fracture.cells;
        let id = *group
            .iter()
            .find(|&&i| cells[i].triangles.contains(&triangle))?;
        let mut state = self.damage.write().unwrap_or_else(PoisonError::into_inner);
        if state.disabled(triangle) {
            return None;
        }
        let total = group.iter().map(|&i| cells[i].weight()).sum::<f32>();
        let first = cells[id].weight() / total;
        if !local && !fatigued && strike.energy_kj < cost * first * cells[id].strength(&state.detached) {
            return None;
        }
        let joinery = matches!(part.role.as_str(), "timber" | "door");
        let direct = if local {
            BTreeSet::from([id])
        } else if joinery {
            group
                .iter()
                .copied()
                .filter(|i| !state.detached.contains(i))
                .collect()
        } else {
            let mut pressure = strike;
            if fatigued {
                pressure.energy_kj = pressure.energy_kj.max(cost * 0.48);
            }
            self.fracture
                .break_cells(id, &pressure, &state.detached)
        };
        let mut broken = direct.clone();
        if direct.len() < group.len() {
            broken.extend(self.fracture.release_islands(group, &state.detached, &direct));
        }
        let released = broken.iter().map(|&i| cells[i].weight()).sum::<f32>();
        let lost = group
            .iter()
            .filter(|i| state.detached.contains(i))
            .map(|&i| cells[i].weight())
            .sum::<f32>();
        let entry = state.structures.entry(part.structure.clone()).or_default();
        let first_split = entry.split.insert(part.piece.clone());
        if released + lost >= 0.33 * total
            && entry.broken.insert(part.piece.clone())
            && part.role == "support"
        {
            entry.supports += 1;
            entry.collapsed = entry.supports >= strike.collapse_after;
        }
        let collapsed = entry.collapsed;
        state.disabled.resize(self.triangles(), false);
        if collapsed {
            self.collapse(&part.structure, &mut state, &mut broken);
        } else if first_split {
            self.remove_panes(&mut state, part);
        }
        let mut rubble = self.rubble.write().unwrap_or_else(PoisonError::into_inner);
        let cost_kj = (cost * (released / total).sqrt()).min(strike.energy_kj / 1.5);
        let density = if joinery { 550. } else { 280. };
        let launch = (1.18 * cost_kj * 1000. / (released * density))
            .sqrt()
            .min(0.85 * strike.closing);
        for &i in &broken {
            let cell = &cells[i];
            state.disabled[cell.triangles.clone()].fill(true);
            state.detached.insert(i);
            let dir = cell.hull.center - strike.point;
            let struck = direct.contains(&i);
            if struck && radius > 0. && dir.length_squared() <= radius * radius {
                state.pulverized.insert(i);
                continue;
            }
            // Loss of support releases the remaining mass to gravity.
            let velocity = if struck {
                let spread = if local {
                    0.12
                } else if joinery {
                    0.25
                } else if radius > 0. {
                    let thickness = 2. * cell.hull.radius(strike.normal);
                    (radius / thickness).min(1.5)
                } else {
                    1.5
                };
                (-strike.normal + dir.normalize() * spread).normalize() * launch
            } else {
                Vec3::ZERO
            };
            cell.release(i, &mut rubble, velocity, density);
        }
        self.refit_walls(&mut rubble, &state);
        state.revision += 1;
        Some(Fracture {
            cost_kj,
            released: broken.len(),
        })
    }

    fn collapse(
        &self,
        building: &str,
        state: &mut super::damage::Damage,
        broken: &mut BTreeSet<usize>,
    ) {
        for ((structure, name), indices) in &self.fracture.groups {
            if structure != building {
                continue;
            }
            state
                .structures
                .entry(structure.clone())
                .or_default()
                .split
                .insert(name.clone());
            broken.extend(
                indices
                    .iter()
                    .copied()
                    .filter(|i| !state.detached.contains(i)),
            );
        }
        for (range, piece) in &self.pieces {
            if piece.structure == building {
                state.disabled[range.clone()].fill(true);
            }
        }
    }

    fn failed(&self, triangle: usize, key: &(String, String), load: Option<Load>) -> Option<bool> {
        let loaded = if let Some(load) = load {
            let mut state = self.damage.write().unwrap_or_else(PoisonError::into_inner);
            if state.disabled(triangle) {
                return None;
            }
            let fraction = state.fatigue.entry(key.clone()).or_default().load(
                load.material,
                load.dt,
                load.impact_kj,
                load.force_n,
            );
            if fraction < 1. {
                return None;
            }
            state.fatigue.remove(key);
            true
        } else {
            false
        };
        Some(loaded)
    }

    fn refit_walls(&self, rubble: &mut super::debris::Rubble, state: &super::damage::Damage) {
        let cells = &self.fracture.cells;
        let mut walls = vec![];
        for ((structure, _), indices) in &self.fracture.groups {
            if !state.structures.contains_key(structure) {
                continue;
            }
            walls.extend(
                indices
                    .iter()
                    .filter(|i| !state.detached.contains(i))
                    .map(|&i| cells[i].hull),
            );
        }
        rubble.set_walls(&walls);
    }
}

impl Obstacles {
    /// Keep current fragments of the struck panel as static supports after sleep.
    pub fn retain_fragments(&self, face: usize) {
        let Some(piece) = self.piece(face) else { return };
        if let Some(ids) = self.fracture.groups.get(&(piece.structure.clone(), piece.piece.clone())) {
            self.rubble.write().unwrap_or_else(PoisonError::into_inner).keep_support(ids);
        }
    }

    /// Highest settled support within a character's step above its floor.
    #[must_use]
    pub fn settled_height(&self, feet: Vec3, step: f32) -> f32 {
        self.rubble.read().unwrap_or_else(PoisonError::into_inner).fixed_height(feet, step)
    }

    /// Release static supports inside the radius and return the number moved.
    pub fn launch_settled(&self, center: Vec3, radius: f32, speed: f32) -> usize {
        let released = self.rubble.write().unwrap_or_else(PoisonError::into_inner)
            .launch_fixed(center, radius, speed);
        // Restart pose updates even if the blast broke no new surfaces.
        if released > 0 {
            self.damage.write().unwrap_or_else(PoisonError::into_inner).revision += 1;
        }
        released
    }
}

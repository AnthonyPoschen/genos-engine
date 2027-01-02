mod species;
use super::{bounds, perpendicular, surface, xyz, Geometry, PlantMesh};
use crate::world::{BoneDualQuat, Bounds, World};
use genos_foliage::tree::{Segment, Tree};
use genos_math::{Mat4, Quat, Vec3};
use std::f32::consts::TAU;
use std::sync::Arc;

#[derive(Clone, Debug)]
pub struct TreeDraw {
    object: usize,
    skin: usize,
    rest: Vec<Segment>,
    revision: u64,
    species: Option<species::Binding>,
}

impl TreeDraw {
    pub fn new(world: &mut World, tree: &Tree) -> Self {
        let mut draw = Self::slot(world, tree);
        draw.replant(world, tree);
        draw
    }

    fn slot(world: &mut World, tree: &Tree) -> Self {
        let skin = world.skins.len();
        world.skins.push(Vec::new());
        let object = world.objects.len();
        let material = surface(world, 0);
        world
            .objects
            .push(Geometry::default().object(extent(tree), material, skin));
        Self {
            object,
            skin,
            rest: Vec::new(),
            revision: 0,
            species: None,
        }
    }

    /// Release the resident geometry while keeping the draw slot for reuse.
    pub fn release(&mut self, world: &mut World) {
        world.remove_branch_shadows(self.object);
        let material = surface(world, 0);
        world.objects[self.object] =
            Geometry::default().object(world.objects[self.object].bounds, material, self.skin);
        world.skins[self.skin] = Vec::new();
        self.rest = Vec::new();
        self.species = None;
    }

    pub fn replant(&mut self, world: &mut World, tree: &Tree) {
        self.species = None;
        let rest = tree.rest_segments();
        self.bind(world, tree, tree_mesh(&rest), rest);
    }

    fn bind(&mut self, world: &mut World, tree: &Tree, mesh: Geometry, rest: Vec<Segment>) {
        if !self.rest.is_empty() {
            world.remove_branch_shadows(self.object);
        }
        let material = surface(world, 0);
        world.objects[self.object] = mesh.object(extent(tree), material, self.skin);
        world.skins[self.skin] = vec![BoneDualQuat::IDENTITY; rest.len()];
        self.rest = rest;
        self.revision = tree.revision();
        world.bind_branch_shadows(self.object, &self.rest);
        self.sync(world, tree);
    }

    /// Bind a normalized mesh to a tree in any state, including a fallen tree.
    pub fn new_plant(
        world: &mut World,
        tree: &Tree,
        mesh: Arc<PlantMesh>,
        yaw: f32,
        height: f32,
    ) -> Self {
        let mut draw = Self::slot(world, tree);
        draw.replant_plant(world, tree, mesh, yaw, height);
        draw
    }

    pub fn replant_plant(
        &mut self,
        world: &mut World,
        tree: &Tree,
        mesh: Arc<PlantMesh>,
        yaw: f32,
        height: f32,
    ) {
        let rest = tree.rest_segments();
        let (geometry, binding) = species::bind(mesh, yaw, height, &rest);
        self.species = Some(binding);
        self.bind(world, tree, geometry, rest);
    }

    pub fn sync(&mut self, world: &mut World, tree: &Tree) {
        if self.revision != tree.revision()
            || self.rest.len() != tree.segments().len()
            || self
                .rest
                .iter()
                .zip(tree.segments())
                .any(|(a, b)| a.detached != b.detached)
        {
            let hidden = world.objects[self.object].hidden;
            if let Some(binding) = &self.species {
                self.replant_plant(
                    world,
                    tree,
                    binding.mesh.clone(),
                    binding.yaw,
                    binding.height,
                );
            } else {
                self.replant(world, tree);
            }
            self.set_hidden(world, hidden);
            return;
        }
        if let crate::DrawKind::SkinnedMesh { pose, .. } = &mut world.objects[self.object].kind {
            *pose = Mat4::from_translation(tree.root()).cols;
        }
        for (index, ((bone, rest), pose)) in world.skins[self.skin]
            .iter_mut()
            .zip(&self.rest)
            .zip(tree.segments())
            .enumerate()
        {
            let from = (rest.end - rest.start).normalize();
            let to = (pose.end - pose.start).normalize();
            let roll = if pose.detached {
                tree.fallen_rotation(index)
            } else {
                Quat::IDENTITY
            };
            let to = Quat::new(-roll.x, -roll.y, -roll.z, roll.w).rotate(to);
            let axis = from.cross(to);
            let cosine = from.dot(to);
            let rotation = if cosine < -0.999_999 {
                Quat::from_axis_angle(perpendicular(from), std::f32::consts::PI)
            } else {
                Quat::new(axis.x, axis.y, axis.z, 1.0 + cosine).normalize()
            };
            let rotation = if roll == Quat::IDENTITY {
                rotation
            } else {
                let a = Vec3::new(roll.x, roll.y, roll.z);
                let b = Vec3::new(rotation.x, rotation.y, rotation.z);
                let v = a * rotation.w + b * roll.w + a.cross(b);
                Quat::new(v.x, v.y, v.z, roll.w * rotation.w - a.dot(b)).normalize()
            };
            let shift = (pose.start - tree.root()) - rotation.rotate(rest.start);
            let v = Vec3::new(rotation.x, rotation.y, rotation.z);
            let dual = (shift * rotation.w + shift.cross(v)) * 0.5;
            *bone = BoneDualQuat {
                real: [rotation.x, rotation.y, rotation.z, rotation.w],
                dual: [dual.x, dual.y, dual.z, -0.5 * shift.dot(v)],
            };
        }
        world.objects[self.object].bounds = if let Some(binding) = &self.species {
            bounds(
                tree.segments()
                    .iter()
                    .zip(&binding.radii)
                    .map(|(s, &radius)| (s.start, radius)),
            )
        } else {
            extent(tree)
        };
    }

    pub fn set_hidden(&self, world: &mut World, hidden: bool) {
        world.objects[self.object].hidden = hidden;
    }
}

fn tree_mesh(rest: &[Segment]) -> Geometry {
    let mut mesh = Geometry::default();
    for (index, &segment) in rest.iter().enumerate() {
        let joint = u16::try_from(index).unwrap_or_default();
        trunk(&mut mesh, segment, joint);
        if segment.leaf {
            leaves(&mut mesh, segment, joint);
        }
    }
    mesh
}

fn extent(tree: &Tree) -> Bounds {
    bounds(tree.segments().iter().flat_map(|s| {
        let crown = if s.leaf {
            (s.end - s.start).length()
        } else {
            s.radius
        };
        [(s.start, s.radius * 1.4), (s.end, crown)]
    }))
}

fn vertex(mesh: &mut Geometry, joint: u16, position: Vec3, normal: Vec3, color: [f32; 3]) {
    mesh.vertices.push(xyz(position));
    mesh.normals.push(xyz(normal));
    mesh.colors.push(color);
    mesh.joints.push([joint, 0, 0, 0]);
    mesh.weights.push([1.0, 0.0, 0.0, 0.0]);
}

fn trunk(mesh: &mut Geometry, part: Segment, joint: u16) {
    let axis = (part.end - part.start).normalize();
    let side = perpendicular(axis);
    let around = |i: u16| {
        let (sin, cos) = (TAU * f32::from(i) / 10.0).sin_cos();
        side * cos + axis.cross(side) * sin
    };
    for i in 0..10 {
        let a = around(i);
        let b = around(i + 1);
        let low = if part.broken {
            part.start
        } else {
            part.start - axis * (0.25 * part.radius)
        };
        let radius = part.radius
            * if part.parent.is_none() && !part.broken {
                1.25
            } else {
                1.0
            };
        let tip = part.radius
            * if part.is_stump() {
                1.0
            } else if part.leaf {
                0.2
            } else {
                0.76
            };
        let wood = [0.36, 0.19, 0.076];
        let bark = [0.14, 0.064, 0.029].map(|c| c * (0.94 + 0.23 * f32::from(i % 3)));
        for (p, n) in [
            (low + a * radius, a),
            (low + b * radius, b),
            (part.end + a * tip, a),
            (part.end + a * tip, a),
            (low + b * radius, b),
            (part.end + b * tip, b),
        ] {
            vertex(mesh, joint, p, n, bark);
        }
        for p in [low, low + b * radius, low + a * radius] {
            vertex(mesh, joint, p, -axis, wood);
        }
        for p in [part.end, part.end + a * tip, part.end + b * tip] {
            vertex(mesh, joint, p, axis, wood);
        }
    }
}

fn leaves(mesh: &mut Geometry, part: Segment, joint: u16) {
    let mut seed = u32::from(joint) + 1;
    let mut random = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let [_, _, lo, hi] = seed.to_le_bytes();
        f32::from(u16::from_le_bytes([lo, hi])) / 65535.0
    };
    let length = (part.end - part.start).length();
    let center = part.start.lerp(part.end, 0.82);
    for _ in 0..360 {
        let (sin, cos) = (TAU * random()).sin_cos();
        let vertical = 2.0 * random() - 1.0;
        let radial = (1.0 - vertical * vertical).sqrt();
        let out = Vec3::new(cos * radial, vertical * 0.8, sin * radial);
        let base = center + out * (length * 0.56 * random().cbrt());
        let axis = (out + Vec3::Y * (0.45 - random())).normalize();
        let size = length * (0.12 + 0.12 * random());
        let cross = Vec3::new(-sin, 0.0, cos) * (size * 0.42);
        let mid = base + axis * (0.47 * size);
        let end = base + axis * size - Vec3::Y * (0.3 * size);
        let normal = (out + Vec3::Y * 0.8).normalize();
        let shade = (0.67 + 0.32 * vertical) * (0.62 + 0.57 * random());
        let color = [0.076 + random() * 0.12, 0.37, 0.044].map(|v| v * shade);
        for p in [
            base,
            mid + cross,
            mid - cross,
            mid - cross,
            mid + cross,
            end,
        ] {
            vertex(mesh, joint, p, normal, color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::DrawKind;
    use genos_foliage::Wind;

    fn points(world: &World, draw: &TreeDraw) -> Vec<Vec3> {
        let DrawKind::SkinnedMesh {
            vertices,
            joints,
            colors,
            pose,
            ..
        } = &world.objects[draw.object].kind
        else {
            panic!("expected tree skin")
        };
        assert!(colors.iter().all(|c| *c == [0.8, 0.5, 0.3]));
        vertices
            .iter()
            .zip(joints.iter())
            .map(|(&[x, y, z], joint)| {
                let BoneDualQuat {
                    real: [i, j, k, w],
                    dual: [a, b, c, d],
                } = world.skins[draw.skin][usize::from(joint[0])];
                let q = Vec3::new(i, j, k);
                let t = Vec3::new(a, b, c);
                let local = Quat::new(i, j, k, w).rotate(Vec3::new(x, y, z))
                    + (t * w - q * d + q.cross(t)) * 2.;
                Mat4::from_cols(*pose).transform_point(local)
            })
            .collect()
    }

    #[test]
    fn species_follows_wind_then_separates_from_the_stump_and_reloads_fallen() {
        let mut world = World::from_scene(genos_scene::Scene::empty(genos_scene::Floor {
            position: Vec3::ZERO,
            half_x: 80.,
            half_z: 80.,
            color: [0.; 3],
        }));
        let root = Vec3::new(10., 4., -8.);
        let mut tree = Tree::new(root, 10., 123);
        let mesh = Arc::new(PlantMesh {
            vertices: vec![
                [-0.02, 0., 0.],
                [0.02, 0., 0.],
                [0., 0.35, 0.],
                [0., 1., 0.],
                [0.01, 0.95, 0.],
                [0., 0.95, 0.01],
            ],
            colors: vec![[0.8, 0.5, 0.3]; 6],
            normals: vec![[0., 0., 1.]; 6],
        });
        let yaw = std::f32::consts::FRAC_PI_2;
        let mut draw = TreeDraw::new_plant(&mut world, &tree, mesh.clone(), yaw, 10.);
        let before = points(&world, &draw);
        assert!((before[0] - root + Vec3::Z * 0.2).length() < 0.001);
        let wind = Wind::new(Vec3::X * 9., 0., 0);
        tree.step(0.25, 0., &wind, &[]);
        draw.sync(&mut world, &tree);
        assert!((points(&world, &draw)[3] - before[3]).length() > 0.1);
        let strike = tree.segments()[0].start.lerp(tree.segments()[0].end, 0.3);
        assert_eq!(tree.hit(strike, Vec3::X * 10000.), Some(0));
        tree.step(0.5, 0.25, &Wind::default(), &[]);
        draw.sync(&mut world, &tree);
        let fallen = points(&world, &draw);
        assert!(fallen.iter().any(|p| (*p - before[0]).length() < 0.05));
        assert!(fallen
            .iter()
            .any(|p| (*p - tree.segments()[3].end).length() < 0.002));
        assert!(fallen.iter().all(|p| (*p - before[3]).length() > 1.));
        draw.release(&mut world);
        assert!(world.objects[draw.object].hidden);
        draw.replant_plant(&mut world, &tree, mesh, yaw, 10.);
        assert_eq!(points(&world, &draw), fallen);
    }
}

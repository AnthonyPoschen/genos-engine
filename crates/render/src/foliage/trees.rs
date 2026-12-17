use super::{bounds, perpendicular, surface, xyz, Geometry};
use crate::world::{BoneDualQuat, Bounds, World};
use genos_foliage::tree::{Segment, Tree};
use genos_math::{Quat, Vec3};
use std::f32::consts::TAU;

#[derive(Clone, Debug)]
pub struct TreeDraw {
    object: usize,
    skin: usize,
    rest: Vec<Segment>,
    revision: u64,
}

impl TreeDraw {
    pub fn new(world: &mut World, tree: &Tree) -> Self {
        let mesh = tree_mesh(tree);
        let skin = world.skins.len();
        world
            .skins
            .push(vec![BoneDualQuat::IDENTITY; tree.segments().len()]);
        let object = world.objects.len();
        let material = surface(world, 0);
        world
            .objects
            .push(mesh.object(extent(tree), material, skin));
        Self {
            object,
            skin,
            rest: tree.segments().to_vec(),
            revision: tree.revision(),
        }
    }

    /// Release the resident geometry while keeping the draw slot for reuse.
    pub fn release(&mut self, world: &mut World) {
        let material = surface(world, 0);
        world.objects[self.object] =
            Geometry::default().object(world.objects[self.object].bounds, material, self.skin);
        world.skins[self.skin] = Vec::new();
        self.rest = Vec::new();
    }

    pub fn replant(&mut self, world: &mut World, tree: &Tree) {
        let material = surface(world, 0);
        world.objects[self.object] = tree_mesh(tree).object(extent(tree), material, self.skin);
        world.skins[self.skin] = vec![BoneDualQuat::IDENTITY; tree.segments().len()];
        self.rest = tree.segments().to_vec();
        self.revision = tree.revision();
    }

    pub fn sync(&mut self, world: &mut World, tree: &Tree) {
        if self.revision != tree.revision() || self.rest.len() != tree.segments().len() {
            let hidden = world.objects[self.object].hidden;
            self.replant(world, tree);
            self.set_hidden(world, hidden);
            return;
        }
        for ((bone, rest), pose) in world.skins[self.skin]
            .iter_mut()
            .zip(&self.rest)
            .zip(tree.segments())
        {
            let from = (rest.end - rest.start).normalize();
            let to = (pose.end - pose.start).normalize();
            let axis = from.cross(to);
            let cosine = from.dot(to);
            let rotation = if cosine < -0.999_999 {
                Quat::from_axis_angle(perpendicular(from), std::f32::consts::PI)
            } else {
                Quat::new(axis.x, axis.y, axis.z, 1.0 + cosine).normalize()
            };
            let shift = pose.start - rotation.rotate(rest.start);
            let v = Vec3::new(rotation.x, rotation.y, rotation.z);
            let dual = (shift * rotation.w + shift.cross(v)) * 0.5;
            *bone = BoneDualQuat {
                real: [rotation.x, rotation.y, rotation.z, rotation.w],
                dual: [dual.x, dual.y, dual.z, -0.5 * shift.dot(v)],
            };
        }
        world.objects[self.object].bounds = extent(tree);
    }

    pub fn set_hidden(&self, world: &mut World, hidden: bool) {
        world.objects[self.object].hidden = hidden;
    }
}

fn tree_mesh(tree: &Tree) -> Geometry {
    let mut mesh = Geometry::default();
    for (index, &segment) in tree.segments().iter().enumerate() {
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

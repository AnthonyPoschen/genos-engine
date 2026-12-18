//! Paint grows a mixture of leaf shapes. Tufts use the same species as the
//! close blades. Every vertex of a stem and its seed head shares a fade.
use super::{xyz, Geometry};
use crate::pack::unorm16;
use genos_foliage::{
    grass::meadow::{stand, Species},
    strand::{Batch, Root},
};
use genos_math::Vec3;

pub(super) fn vertex_estimate(batch: &Batch) -> usize {
    let vertices = if batch.spacing() <= 1 { 10 } else { 3 };
    batch.roots().len() * vertices
}

pub(super) fn grow(mesh: &mut Geometry, batch: &Batch, base: u16, tint: Option<[f32; 3]>) {
    let match_terrain = tint.is_none() && crate::gate::guard(crate::gate::GRASS_CANOPY);
    let side = batch.spacing();
    let spacing = if crate::gate::guard(crate::gate::GRASS_LOD) {
        side
    } else {
        0
    };
    for (index, root) in batch.roots().iter().enumerate() {
        let [u, v] = root.uv;
        let (species, dryness) = stand(root.position);
        // Preserve two bits for species. The remaining bits encode the
        // canopy colour index shared with grass_palette.glsl.
        let canopy = if match_terrain {
            1 + (unorm16(0.5 + 0.5 * dryness) >> 2).min(16382)
        } else {
            0
        };
        let (kind, breadth, splay, green, ripe) = match species {
            Species::Fescue => (1, 0.64, 0.58, [0.12, 0.258, 0.144], [0.31, 0.427, 0.205]),
            Species::Ryegrass => (2, 1., 0.36, [0.147, 0.304, 0.085], [0.392, 0.469, 0.157]),
            Species::WildOat => (3, 0.74, 0.4, [0.135, 0.258, 0.082], [0.471, 0.456, 0.174]),
        };
        let seed = (u * 17.31 + v * 241.).fract();
        let packed = (canopy << 2) | kind;
        if side >= 4 {
            // The three coincident vertices hold the root, slope, fan radius
            // and blade dimensions. grass_tuft.glsl builds the actual geometry.
            let fan = batch.footprints()[index];
            let metres = f32::from(side);
            for edge in [-1., 1., 0.] {
                mesh.vertices.push(xyz(root.position));
                mesh.normals.push([fan.slope[0], 1., fan.slope[1]]);
                mesh.texcoords.push([edge, root.length]);
                mesh.colors.push(tint.unwrap_or(green));
                mesh.joints
                    .push([u16::from(spacing > 0), side, packed, unorm16(seed)]);
                mesh.weights
                    .push([u, v, fan.radius / metres, root.width / metres]);
            }
            continue;
        }
        let (sin, cos) = (u * 168. + v * 241.).sin_cos();
        let heading = Vec3::new(cos, 0., sin);
        let axis = (root.direction + heading * splay * (0.75 + 0.25 * sin)).normalize();
        let warm = (0.46 + cos * 0.32 + sin * 0.2) * (1. - 0.45 * seed);
        let blade = Blade {
            root,
            base_color: tint
                .unwrap_or_else(|| std::array::from_fn(|j| green[j] + (ripe[j] - green[j]) * warm)),
            joints: [base, spacing, packed, unorm16(seed)],
            axis,
            half_width: Vec3::new(sin, 0., -cos) * (root.width * 0.5 * breadth),
        };
        let flower = tint.is_none()
            && match species {
                Species::WildOat => seed < 0.09,
                Species::Ryegrass => seed < 0.014,
                Species::Fescue => false,
            };
        if flower {
            blade.seed_head(mesh);
        } else {
            blade.leaf(
                mesh,
                if species == Species::Fescue {
                    0.48
                } else {
                    0.79
                },
            );
        }
    }
}

struct Blade<'a> {
    root: &'a Root,
    base_color: [f32; 3],
    joints: [u16; 4],
    axis: Vec3,
    half_width: Vec3,
}

impl Blade<'_> {
    fn vertex(&self, mesh: &mut Geometry, t: f32, edge: f32, color: [f32; 3]) {
        let offset = self.half_width * edge;
        let [u, v] = self.root.uv;
        mesh.vertices.push(xyz(self.root.position));
        mesh.normals.push(xyz(self.axis));
        mesh.texcoords.push([t, self.root.length]);
        mesh.colors.push(color);
        mesh.joints.push(self.joints);
        mesh.weights
            .push([u, v, 0.5 + offset.x * 0.25, 0.5 + offset.z * 0.25]);
    }

    fn leaf(&self, mesh: &mut Geometry, taper: f32) {
        for (t, edge) in [
            (0., -1.),
            (0., 1.),
            (0.5, -taper),
            (0.5, -taper),
            (0., 1.),
            (0.5, taper),
            (0.5, -taper),
            (0.5, taper),
            (1., 0.),
        ] {
            self.vertex(
                mesh,
                t,
                edge,
                self.base_color
                    .map(|c| c * (0.25 + 0.94 * t + edge * 0.065)),
            );
        }
    }

    fn seed_head(&self, mesh: &mut Geometry) {
        let oat = self.joints[2] & 3 == 3;
        let neck = if oat { 0.81 } else { 0.87 };
        let ear = if oat {
            [0.72, 0.60, 0.30]
        } else {
            [0.53, 0.58, 0.22]
        };
        let width = if oat { 0.55 } else { 0.43 };
        for (t, edge) in [(0., -0.27), (0., 0.27), (neck, 0.)] {
            self.vertex(
                mesh,
                t,
                edge,
                self.base_color.map(|c| c * (0.35 + 0.66 * t)),
            );
        }
        if oat {
            // Stagger the hanging spikelets to either side of the panicle.
            for (at, end, lateral) in [(0.86, 0.79, 1.9), (0.91, 0.84, -1.7), (0.95, 0.9, 1.48)] {
                self.vertex(mesh, at, 0., ear);
                self.vertex(mesh, end, lateral, ear.map(|c| c * 0.68));
                self.vertex(mesh, at - 0.012, lateral * 0.82, ear.map(|c| c * 0.92));
            }
        }
        let mid = neck + (1. - neck) * 0.38;
        for (t, edge) in [
            (neck, 0.),
            (mid, width),
            (mid, -width),
            (mid, -width),
            (mid, width),
            (1., 0.),
        ] {
            self.vertex(mesh, t, edge, ear.map(|c| c * (0.84 + 0.11 * edge)));
        }
    }
}

//! Paint grows a mixture of leaf shapes. Tufts use the same species as the
//! close blades. Every vertex of a stem and its seed head shares a fade.
use super::{xyz, Geometry};
use crate::pack::unorm16;
use genos_foliage::{
    grass::meadow::{stand, Species},
    strand::{Batch, Root},
};
use genos_math::Vec3;

fn tuft_layout(side: u16) -> (u16, f32, f32) {
    match side {
        0 | 1 => (1_u16, 0.5, 0.),
        4 => (9, 0.23, 0.18),
        8 => (7, 0.15, 0.29),
        16 => (7, 0.10, 0.29),
        64 => (4, 0.10, 0.5),
        _ => (2, 0.135, 0.66),
    }
}

// Reserve all six vertex streams once when a patch enters the view. Allow
// for occasional spikelets up close and seed heads on the smaller tufts.
pub(super) fn vertex_estimate(batch: &Batch) -> usize {
    let side = batch.spacing();
    let per_blade = match side {
        0 | 1 => 10,
        4 | 8 => 4,
        _ => 3,
    };
    batch.roots().len() * usize::from(tuft_layout(side).0) * per_blade
}

// Include the tallest stem and the full splay in the patch culling bounds.
pub(super) fn radius(root: &Root, side: u16) -> f32 {
    let (_, _, spread) = tuft_layout(side);
    let tallest = if side <= 1 { 1. } else { 0.87 + 0.15 + 0.12 };
    root.length * tallest + spread + root.width
}

pub(super) fn grow(mesh: &mut Geometry, batch: &Batch, base: u16, tint: Option<[f32; 3]>) {
    let match_terrain = tint.is_none() && crate::gate::guard(crate::gate::GRASS_CANOPY);
    let side = batch.spacing();
    let spacing = if crate::gate::guard(crate::gate::GRASS_LOD) {
        side
    } else {
        0
    };
    let (blades, width, spread) = tuft_layout(side);
    for root in batch.roots() {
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
        for i in 0..blades {
            let (sin, cos) = (u * 168. + v * 241. + f32::from(i) * 2.4).sin_cos();
            let phase = (u * 17.31 + v * 241. + f32::from(i) * 0.618).fract();
            let heading = Vec3::new(cos, 0., sin);
            let axis = (root.direction
                + heading * (splay + if side > 4 { 0.34 } else { 0. }) * (0.75 + 0.25 * sin))
                .normalize();
            let length = if side <= 1 {
                root.length
            } else {
                root.length * (0.87 + 0.15 * sin + 0.12 * phase)
            };
            let warm = (0.46 + cos * 0.32 + sin * 0.2) * (1. - 0.45 * phase);
            let blade = Blade {
                root,
                base_color: tint.unwrap_or_else(|| {
                    std::array::from_fn(|j| green[j] + (ripe[j] - green[j]) * warm)
                }),
                joints: [base, spacing, (canopy << 2) | kind, unorm16(phase)],
                axis,
                length,
                half_width: Vec3::new(sin, 0., -cos) * (root.width * width * breadth),
                offset: heading * (spread * (0.7 + 0.3 * cos)),
            };
            let flower = tint.is_none()
                && match species {
                    Species::WildOat => phase < 0.09,
                    Species::Ryegrass => phase < 0.014,
                    Species::Fescue => false,
                };
            if side <= 8 && flower {
                blade.seed_head(mesh);
            } else if side <= 1 {
                blade.leaf(
                    mesh,
                    if species == Species::Fescue {
                        0.48
                    } else {
                        0.79
                    },
                );
            } else {
                blade.tuft(mesh, side);
            }
        }
    }
}

struct Blade<'a> {
    root: &'a Root,
    base_color: [f32; 3],
    joints: [u16; 4],
    axis: Vec3,
    length: f32,
    half_width: Vec3,
    offset: Vec3,
}

impl Blade<'_> {
    fn vertex(&self, mesh: &mut Geometry, t: f32, edge: f32, color: [f32; 3]) {
        let offset = self.offset + self.half_width * edge;
        let [u, v] = self.root.uv;
        mesh.vertices.push(xyz(self.root.position));
        mesh.normals.push(xyz(self.axis));
        mesh.texcoords.push([t, self.length]);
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

    fn tuft(&self, mesh: &mut Geometry, side: u16) {
        // The upper, sunlit part of a leaf covers less of the triangle
        // than it does on an arched ribbon. Keep its mean colour as
        // the small tufts merge into the surrounding field.
        let (mean, contrast) = match side {
            4 => (0.77, 0.48),
            8 => (0.86, 0.30),
            16 => (0.90, 0.20),
            _ => (0.85, 0.16),
        };
        for (t, edge) in [(0., -1.), (0., 1.), (1., 0.)] {
            self.vertex(
                mesh,
                t,
                edge,
                self.base_color.map(|c| c * (mean + contrast * (t - 0.44))),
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
        if oat && self.joints[1] <= 1 {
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

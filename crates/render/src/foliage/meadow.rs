//! Paint grows a mixture of leaf shapes. Tufts use the same species as the
//! close blades. Every vertex of a stem and its seed head shares a fade.
use super::{xyz, Geometry};
use crate::pack::unorm16;
use genos_foliage::{
    grass::meadow::{stand, Species},
    strand::Batch,
};
use genos_math::Vec3;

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
        let color =
            tint.unwrap_or_else(|| std::array::from_fn(|j| green[j] + (ripe[j] - green[j]) * warm));
        let half_width = Vec3::new(sin, 0., -cos) * (root.width * 0.5 * breadth);
        let flower = tint.is_none()
            && match species {
                Species::WildOat => seed < 0.09,
                Species::Ryegrass => seed < 0.014,
                Species::Fescue => false,
            };
        // grass_blade in strands.glsl uses corner IDs 0..3 for leaves,
        // 3..6 for seed heads and 6..9 for the hanging oat spikelets.
        let corners = match (flower, species) {
            (false, _) => 0_u8..3,
            (true, Species::WildOat) => 3..9,
            (true, _) => 3..6,
        };
        for corner in corners {
            mesh.vertices.push(xyz(root.position));
            mesh.normals.push(xyz(axis));
            mesh.texcoords.push([f32::from(corner), root.length]);
            mesh.colors.push(color);
            mesh.joints.push([base, spacing, packed, unorm16(seed)]);
            mesh.weights
                .push([u, v, 0.5 + half_width.x * 0.25, 0.5 + half_width.z * 0.25]);
        }
    }
}

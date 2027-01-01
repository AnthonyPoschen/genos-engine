//! UE 5.7 Nanite Foliage Assembly and cook-time Dynamic Wind metadata export.
//!
//! Generates reusable part meshes, local bone-attached instances, and bottom-up
//! skeletal wind physics metadata from a [`PlantRecipe`].

mod builders;

use crate::procedural::{PlantKind, PlantRecipe};
use genos_math::{Quat, Vec3};

/// Default volumetric density for living wood in kg/m^3.
pub const WOOD_DENSITY_KG_PER_M3: f32 = 600.0;
/// Default areal density for foliage leaves and needles in kg/m^2.
pub const LEAF_DENSITY_KG_PER_M2: f32 = 0.18;

/// Material density class for an assembly part mesh.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FoliageDensityKind {
    /// Structural wood (trunk, limbs, stems); volumetric density in kg/m^3.
    Wood,
    /// Foliage canopy (leaves, needle sprays, grass blades); areal density in kg/m^2.
    Leaf,
}

impl FoliageDensityKind {
    /// Physically plausible default density (kg/m^3 for [`Self::Wood`], kg/m^2 for [`Self::Leaf`]).
    #[must_use]
    pub const fn default_density(self) -> f32 {
        match self {
            Self::Wood => WOOD_DENSITY_KG_PER_M3,
            Self::Leaf => LEAF_DENSITY_KG_PER_M2,
        }
    }
}

/// Reusable local-space geometry for one modular foliage part.
#[derive(Clone, Debug, PartialEq)]
pub struct AssemblyPartMesh {
    pub id: u32,
    pub name: String,
    pub density: FoliageDensityKind,
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub indices: Vec<u32>,
}

/// One placement of a reusable [`AssemblyPartMesh`] attached to a skeletal bone.
#[derive(Clone, Debug, PartialEq)]
pub struct AssemblyInstance {
    pub part_id: u32,
    pub bone_index: u16,
    pub position: [f32; 3],
    /// Unit quaternion in `[x, y, z, w]` order.
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
}

/// Per-bone cook-time Dynamic Wind physics metadata, ordered parent-before-child.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindBoneData {
    pub bone_index: u16,
    pub parent: Option<u16>,
    pub rest_position: [f32; 3],
    pub mass: f32,
    pub center_of_mass: [f32; 3],
    pub center_of_pressure: [f32; 3],
    pub wind_area: f32,
    pub cumulative_mass: f32,
    pub cumulative_wind_area: f32,
}

/// Complete Nanite Foliage Assembly with reusable parts, instances, and wind bones.
#[derive(Clone, Debug, PartialEq)]
pub struct PlantAssembly {
    pub parts: Vec<AssemblyPartMesh>,
    pub instances: Vec<AssemblyInstance>,
    pub bones: Vec<WindBoneData>,
}

impl PlantRecipe {
    /// Export a reusable Nanite Foliage Assembly and bottom-up [`WindBoneData`] hierarchy.
    #[must_use]
    pub fn generate_assembly(&self) -> PlantAssembly {
        let growth = self.growth.bounded();
        let (parts, instances, bone_defs) = match self.kind {
            PlantKind::Fir => builders::build_fir(self.seed, growth),
            PlantKind::Broadleaf => builders::build_broadleaf(self.seed, growth),
            PlantKind::Shrub => builders::build_shrub(self.seed, growth),
            PlantKind::Grass => builders::build_grass(self.seed, growth),
        };
        let bones = compute_wind_bones(&parts, &instances, &bone_defs);
        PlantAssembly {
            parts,
            instances,
            bones,
        }
    }
}

#[derive(Clone, Copy)]
struct BoneDef {
    parent: Option<u16>,
    rest_position: Vec3,
}

fn xyz(v: Vec3) -> [f32; 3] {
    [v.x, v.y, v.z]
}

struct InstancePhysics {
    mass: f32,
    center_of_mass: Vec3,
    wind_area: f32,
    center_of_pressure: Vec3,
}

fn measure_instance(part: &AssemblyPartMesh, inst: &AssemblyInstance) -> InstancePhysics {
    let pos = Vec3::new(inst.position[0], inst.position[1], inst.position[2]);
    let rot = Quat::new(
        inst.rotation[0],
        inst.rotation[1],
        inst.rotation[2],
        inst.rotation[3],
    )
    .normalize();
    let scale = Vec3::new(inst.scale[0], inst.scale[1], inst.scale[2]);
    let to_local = |p: [f32; 3]| {
        rot.rotate(Vec3::new(
            p[0] * scale.x,
            p[1] * scale.y,
            p[2] * scale.z,
        ))
    };

    let (mut area_sum, mut area_moment) = (0.0_f32, Vec3::ZERO);
    let (mut signed_vol, mut vol_moment) = (0.0_f32, Vec3::ZERO);
    for &[i0, i1, i2] in part.indices.as_chunks::<3>().0 {
        let (Some(&p0), Some(&p1), Some(&p2)) = (
            part.positions
                .get(usize::try_from(i0).unwrap_or(usize::MAX)),
            part.positions
                .get(usize::try_from(i1).unwrap_or(usize::MAX)),
            part.positions
                .get(usize::try_from(i2).unwrap_or(usize::MAX)),
        ) else {
            continue;
        };
        let (l0, l1, l2) = (to_local(p0), to_local(p1), to_local(p2));
        let (v0, v1, v2) = (pos + l0, pos + l1, pos + l2);
        let area = 0.5 * (v1 - v0).cross(v2 - v0).length();
        if area > 0.0 && area.is_finite() {
            area_sum += area;
            area_moment += (v0 + v1 + v2) * (area / 3.0);
        }
        if part.density == FoliageDensityKind::Wood {
            let tet = l0.dot(l1.cross(l2)) / 6.0;
            if tet.is_finite() {
                signed_vol += tet;
                vol_moment += (v0 + v1 + v2 + pos) * (0.25 * tet);
            }
        }
    }

    let area_center = if area_sum > f32::MIN_POSITIVE {
        area_moment * (1.0 / area_sum)
    } else {
        pos
    };
    let density = part.density.default_density();
    let (mass, center_of_mass, wind_area) = match part.density {
        FoliageDensityKind::Wood => {
            let vol = signed_vol.abs();
            let (m, com) = if vol > 1.0e-12 {
                (vol * density, vol_moment * (1.0 / signed_vol))
            } else {
                (area_sum * 0.01 * density, area_center)
            };
            (m, com, area_sum * 0.5)
        }
        FoliageDensityKind::Leaf => (area_sum * density, area_center, area_sum),
    };
    InstancePhysics {
        mass,
        center_of_mass,
        wind_area,
        center_of_pressure: area_center,
    }
}

fn compute_wind_bones(
    parts: &[AssemblyPartMesh],
    instances: &[AssemblyInstance],
    bone_defs: &[BoneDef],
) -> Vec<WindBoneData> {
    let count = bone_defs.len();
    let mut local_mass = vec![0.0_f32; count];
    let mut local_area = vec![0.0_f32; count];
    let mut mass_moments = vec![Vec3::ZERO; count];
    let mut pressure_moments = vec![Vec3::ZERO; count];

    for inst in instances {
        let bone_idx = usize::from(inst.bone_index);
        let Some(part) = parts.iter().find(|p| p.id == inst.part_id) else {
            continue;
        };
        if bone_idx >= count {
            continue;
        }
        let phys = measure_instance(part, inst);
        local_mass[bone_idx] += phys.mass;
        local_area[bone_idx] += phys.wind_area;
        mass_moments[bone_idx] += phys.center_of_mass * phys.mass;
        pressure_moments[bone_idx] += phys.center_of_pressure * phys.wind_area;
    }

    let mut cum_mass = local_mass.clone();
    let mut cum_area = local_area.clone();
    let mut cum_mass_moments = mass_moments;
    let mut cum_pressure_moments = pressure_moments;
    for i in (0..count).rev() {
        if let Some(parent) = bone_defs[i].parent {
            let p = usize::from(parent);
            if p < i {
                let (cm, ca) = (cum_mass[i], cum_area[i]);
                let (mm, pm) = (cum_mass_moments[i], cum_pressure_moments[i]);
                cum_mass[p] += cm;
                cum_area[p] += ca;
                cum_mass_moments[p] += mm;
                cum_pressure_moments[p] += pm;
            }
        }
    }

    (0..count)
        .map(|i| {
            let rest = bone_defs[i].rest_position;
            let com = if cum_mass[i] > f32::MIN_POSITIVE {
                cum_mass_moments[i] * (1.0 / cum_mass[i])
            } else {
                rest
            };
            let cop = if cum_area[i] > f32::MIN_POSITIVE {
                cum_pressure_moments[i] * (1.0 / cum_area[i])
            } else {
                rest
            };
            WindBoneData {
                bone_index: u16::try_from(i).unwrap_or(u16::MAX),
                parent: bone_defs[i].parent,
                rest_position: xyz(rest),
                mass: local_mass[i],
                center_of_mass: xyz(com),
                center_of_pressure: xyz(cop),
                wind_area: local_area[i],
                cumulative_mass: cum_mass[i],
                cumulative_wind_area: cum_area[i],
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{FoliageDensityKind, PlantAssembly};
    use crate::procedural::{PlantKind, PlantRecipe};

    const ALL_KINDS: [PlantKind; 4] = [
        PlantKind::Fir,
        PlantKind::Broadleaf,
        PlantKind::Shrub,
        PlantKind::Grass,
    ];

    fn assert_valid(assembly: &PlantAssembly) {
        for part in &assembly.parts {
            assert_eq!(part.positions.len(), part.normals.len());
            assert_ne!(part.indices.len(), 0);
            assert_eq!(part.indices.len() % 3, 0);
            assert!(part.positions.iter().flatten().all(|v| v.is_finite()));
            assert!(part.normals.iter().flatten().all(|v| v.is_finite()));
        }
        for inst in &assembly.instances {
            assert!(inst.position.iter().all(|v| v.is_finite()));
            assert!(inst.rotation.iter().all(|v| v.is_finite()));
            assert!(inst.scale.iter().all(|v| v.is_finite()));
        }
        for bone in &assembly.bones {
            assert!(bone.rest_position.iter().all(|v| v.is_finite()));
            assert!(bone.center_of_mass.iter().all(|v| v.is_finite()));
            assert!(bone.center_of_pressure.iter().all(|v| v.is_finite()));
            assert!(bone.mass.is_finite() && bone.mass >= 0.0);
            assert!(bone.wind_area.is_finite() && bone.wind_area >= 0.0);
            assert!(bone.cumulative_mass.is_finite() && bone.cumulative_mass >= 0.0);
            assert!(bone.cumulative_wind_area.is_finite() && bone.cumulative_wind_area >= 0.0);
        }
    }

    #[test]
    fn assembly_generation_is_deterministic() {
        for kind in ALL_KINDS {
            let mut recipe = PlantRecipe::new(kind, 42);
            recipe.growth.spread = 1.25;
            recipe.growth.lift = 0.15;
            recipe.growth.bend = [0.12, -0.08];
            let first = recipe.generate_assembly();
            let second = recipe.generate_assembly();
            assert_eq!(first, second, "{kind:?} assembly must be deterministic");
            for (a, b) in first.bones.iter().zip(&second.bones) {
                assert_eq!(a.cumulative_mass.to_bits(), b.cumulative_mass.to_bits());
                assert_eq!(
                    a.cumulative_wind_area.to_bits(),
                    b.cumulative_wind_area.to_bits()
                );
            }
            assert_valid(&first);
        }
    }

    #[test]
    fn trees_and_shrubs_reuse_parts_across_instances() {
        for kind in [PlantKind::Fir, PlantKind::Broadleaf, PlantKind::Shrub] {
            let assembly = PlantRecipe::new(kind, 77).generate_assembly();
            assert_ne!(assembly.parts.len(), 0);
            assert!(assembly.instances.len() > assembly.parts.len());
            for inst in &assembly.instances {
                assert!(assembly.parts.iter().any(|p| p.id == inst.part_id));
                assert!(usize::from(inst.bone_index) < assembly.bones.len());
            }
            assert_valid(&assembly);
        }
    }

    #[test]
    fn wind_metadata_accumulates_bottom_up_to_root() {
        for kind in ALL_KINDS {
            let assembly = PlantRecipe::new(kind, 109).generate_assembly();
            assert_ne!(assembly.bones.len(), 0);
            let root = assembly.bones[0];
            assert_eq!(root.parent, None);
            assert!(root.cumulative_mass > 0.0 && root.cumulative_mass.is_finite());
            assert!(root.cumulative_wind_area > 0.0 && root.cumulative_wind_area.is_finite());

            let child_mass: f32 = assembly.bones[1..].iter().map(|b| b.mass).sum();
            let child_area: f32 = assembly.bones[1..].iter().map(|b| b.wind_area).sum();
            assert!(root.cumulative_mass + 1.0e-5 >= child_mass);
            assert!(root.cumulative_wind_area + 1.0e-5 >= child_area);

            for bone in &assembly.bones {
                if let Some(parent) = bone.parent {
                    assert!(parent < bone.bone_index);
                }
                let direct_m: f32 = assembly
                    .bones
                    .iter()
                    .filter(|c| c.parent == Some(bone.bone_index))
                    .map(|c| c.cumulative_mass)
                    .sum();
                let direct_a: f32 = assembly
                    .bones
                    .iter()
                    .filter(|c| c.parent == Some(bone.bone_index))
                    .map(|c| c.cumulative_wind_area)
                    .sum();
                assert!((bone.cumulative_mass - (bone.mass + direct_m)).abs() <= 1.0e-4);
                assert!((bone.cumulative_wind_area - (bone.wind_area + direct_a)).abs() <= 1.0e-4);
            }
        }
    }

    #[test]
    fn broadleaf_and_fir_separate_wood_and_leaf_parts() {
        for kind in [PlantKind::Broadleaf, PlantKind::Fir] {
            let assembly = PlantRecipe::new(kind, 2026).generate_assembly();
            assert!(assembly
                .parts
                .iter()
                .any(|p| p.density == FoliageDensityKind::Wood));
            assert!(assembly
                .parts
                .iter()
                .any(|p| p.density == FoliageDensityKind::Leaf));
            assert!(
                FoliageDensityKind::Wood.default_density()
                    > FoliageDensityKind::Leaf.default_density()
            );
        }
    }
}

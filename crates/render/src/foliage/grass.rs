//! Landscape and painted grass share the plant placement and wind path.
use super::spatial::{Batch, BatchKind};
use super::{plants, xyz, BoneDualQuat, Plant, PlantMesh, Vec3, World};
use genos_foliage::grass::{Grass, GrassBundle};
use std::{collections::BTreeMap, sync::Arc};

const FORMS: usize = 8;
const MOWN: usize = FORMS * 3;
const VARIANTS: usize = MOWN + FORMS;

/// Return the same near grass geometry used for the eight built-in forms.
#[must_use]
pub fn grass_preview(form: usize) -> PlantMesh {
    tuft(form % FORMS)
}

/// The same geometry supplies both Nanite and conventional instanced draws.
fn tuft(variant: usize) -> PlantMesh {
    let mown = variant >= MOWN;
    let crowns = if mown { 16_u16 } else { 6 };
    let blades = crowns * 7;
    let vertices = usize::from(blades) * 3;
    let mut mesh = PlantMesh {
        vertices: Vec::with_capacity(vertices),
        normals: Vec::with_capacity(vertices),
        colors: Vec::with_capacity(vertices),
    };
    let Ok(form) = u16::try_from(variant) else {
        unreachable!("grass variant {variant} exceeds the built-in range");
    };
    let phase = f32::from(form) * 0.79;
    let (radius, width) = match variant / FORMS {
        0 => (2.38, 0.012),
        1 => (1.8, 0.27),
        2 => (9.5, 1.9),
        _ => (2.34, 0.075),
    };
    let canopy = crate::gate::guard(crate::gate::GRASS_CANOPY);
    for i in 0..blades {
        let angle = 2.4 * f32::from(i) + phase;
        let (s, c) = angle.sin_cos();
        // Each crown has upright inner leaves and shorter, wider outer leaves.
        let crown = f32::from(i / 7);
        let leaf = f32::from(i % 7) / 6.;
        let (a, b) = (angle + 0.31 * c + 1.3 * crown).sin_cos();
        let axis = Vec3::new(a, 0., b);
        let spread = Vec3::new(b, 0., -a);
        let (u, v) = (2.4 * crown + phase).sin_cos();
        let fraction = (crown + 0.24) / f32::from(crowns);
        let centre = Vec3::new(u, 0., v) * (radius * fraction.sqrt());
        let vigor = 0.95 + 0.13 * (crown * 7.13 + phase).cos();
        let offset = centre + spread * (0.085 * leaf * radius);
        let bend = spread * ((0.11 + 0.76 * leaf) * vigor * (radius / 2.2));
        let height = if mown {
            (1.13 - 0.36 * leaf + 0.19 * a) * vigor
        } else {
            (0.98 - 0.27 * leaf + 0.14 * a) * vigor
        };
        let side = axis * (width * (1. + 0.17 * s));
        let base = offset - Vec3::Y * 0.075;
        let tip = offset + Vec3::Y * height + bend;
        for p in [base - side, base + side, tip] {
            mesh.vertices.push(xyz(p));
            mesh.normals.push(xyz((Vec3::Y - bend * p.y).normalize()));
            let light = if canopy {
                (0.34 + 0.96 * p.y) * (1. + if mown { 0.38 } else { 0.97 } * c)
            } else {
                1.
            };
            let color = if mown {
                let dry = (phase + crown * 4.17).sin();
                [0.133 + 0.045 * dry + 0.022 * s, 0.222 + 0.036 * dry, 0.043]
            } else {
                [0.133 + 0.032 * s, 0.245, 0.022]
            };
            mesh.colors.push(color.map(|channel| channel * light));
        }
    }
    mesh
}

#[derive(Clone, Debug, Default)]
struct Slots {
    objects: Vec<usize>,
    active: usize,
}

#[derive(Clone, Debug)]
struct Imported {
    rigid: bool,
    vertices: Arc<[[f32; 3]]>,
    normals: Arc<[[f32; 3]]>,
    colors: Arc<[[f32; 3]]>,
}

/// Preview a named bundle with the same geometry as the brush.
#[must_use]
pub fn bundle_preview(id: &str) -> Option<PlantMesh> {
    let bundle = GrassBundle::parse(id)?;
    Some(tuft(if bundle.dense { MOWN + bundle.form } else { bundle.form }))
}

/// Placements in the mesh order of the draw that prepared them.
pub struct GrassGroups {
    variants: Vec<Vec<Plant>>,
    prepared: BTreeMap<usize, (super::Bounds, Batch)>,
}

#[derive(Clone, Debug)]
pub struct GrassDraw {
    slots: Vec<Slots>,
    imports: Vec<Imported>,
    ids: BTreeMap<String, usize>,
    detail_ids: BTreeMap<String, usize>,
}

impl Default for GrassDraw {
    fn default() -> Self {
        Self {
            slots: vec![Slots::default(); VARIANTS],
            imports: Vec::new(),
            ids: BTreeMap::new(),
            detail_ids: BTreeMap::new(),
        }
    }
}

impl GrassDraw {
    pub fn new(world: &mut World, grass: &Grass) -> Self {
        let mut draw = Self::default();
        draw.replant(world, grass);
        draw
    }

    #[must_use]
    pub fn has_mesh(&self, id: &str) -> bool {
        GrassBundle::parse(id).is_some() || self.ids.contains_key(id)
    }

    /// Forget object handles after replacing the world. Retain the mesh library.
    pub fn reset_slots(&mut self) {
        self.slots.fill_with(Slots::default);
    }

    /// Register an immutable, vertex-coloured triangle mesh for weighted brushes.
    /// Keep its horizontal pivot and ground the base at zero. Placement heights
    /// then scale the whole mesh uniformly, independent of its source units.
    ///
    /// # Errors
    /// Rejects missing IDs, malformed triangle streams and degenerate heights.
    pub fn register_mesh(&mut self, id: &str, mesh: PlantMesh) -> Result<(), String> {
        if self.has_mesh(id) {
            return Ok(());
        }
        let index = self.import(id, mesh, false)?;
        self.ids.insert(id.to_owned(), index);
        Ok(())
    }

    /// Load each rigid variant once, retaining its authored support point.
    ///
    /// # Errors
    /// Returns the asset loader or mesh validation error for an invalid variant.
    pub fn load_details<'a>(
        &mut self,
        ids: impl Iterator<Item = &'a str>,
        mut load: impl FnMut(&str) -> Result<PlantMesh, String>,
    ) -> Result<(), String> {
        for id in ids {
            if !self.detail_ids.contains_key(id) {
                let index = load(id)
                    .and_then(|mesh| self.import(id, mesh, true))
                    .map_err(|e| format!("terrain detail {id}: {e}"))?;
                self.detail_ids.insert(id.to_owned(), index);
            }
        }
        Ok(())
    }

    fn import(&mut self, id: &str, mut mesh: PlantMesh, rigid: bool) -> Result<usize, String> {
        let n = mesh.vertices.len();
        if id.trim().is_empty()
            || n == 0
            || !n.is_multiple_of(3)
            || mesh.normals.len() != n
            || mesh.colors.len() != n
            || !mesh
                .vertices
                .iter()
                .chain(&mesh.normals)
                .chain(&mesh.colors)
                .flatten()
                .all(|v| v.is_finite())
        {
            return Err(format!(
                "invalid grass mesh {id:?}: expected finite coloured triangles"
            ));
        }
        let (lo, hi) = mesh
            .vertices
            .iter()
            .fold((f32::MAX, f32::MIN), |(lo, hi), p| {
                (lo.min(p[1]), hi.max(p[1]))
            });
        let height = hi - lo;
        if height <= 0. || !height.is_finite() {
            return Err(format!(
                "invalid grass mesh {id:?}: expected positive vertical extent"
            ));
        }
        let origin = if rigid { 0. } else { lo };
        for [x, y, z] in &mut mesh.vertices {
            *x /= height;
            *y = (*y - origin) / height;
            *z /= height;
            if !x.is_finite() || !y.is_finite() || !z.is_finite() {
                return Err(format!("invalid grass mesh {id:?}: extent overflow"));
            }
        }
        self.imports.push(Imported {
            rigid,
            vertices: mesh.vertices.into(),
            normals: mesh.normals.into(),
            colors: mesh.colors.into(),
        });
        self.slots.push(Slots::default());
        Ok(self.slots.len() - 1)
    }

    fn variant(&self, index: usize, mesh: Option<&str>) -> Option<usize> {
        let Some(id) = mesh else {
            return Some(index);
        };
        if let Some(choice) = GrassBundle::parse(id) {
            return Some(index / FORMS * FORMS + choice.form);
        }
        self.ids.get(id).copied()
    }

    /// Reuse the immutable tuft meshes and material slots across terrain edits.
    pub fn replant(&mut self, world: &mut World, grass: &Grass) {
        let variants = self.groups(grass, world.vegetation_focal_px);
        self.install(world, grass, GrassGroups { variants, prepared: BTreeMap::new() });
    }

    /// Keep the existing mesh handles and prepare their spatial trees off-thread.
    /// Recreate the worker on palette edits or when resetting the draw slots.
    pub fn preparer(&self, world: &World) -> impl Fn(&Grass, f32) -> GrassGroups + Send + 'static {
        let draw = self.clone();
        let objects: Vec<Vec<_>> = self.slots.iter().map(|slots| {
            slots.objects.iter().map(|&id| (id, world.objects[id].clone())).collect()
        }).collect();
        move |grass, focal| {
            let variants = draw.groups(grass, focal);
            let mut ids = Vec::new();
            let mut inputs = Vec::new();
            for (group, slots) in variants.iter().zip(&objects) {
                for (batch, (id, mesh)) in group.chunks(usize::from(u16::MAX)).zip(slots) {
                    ids.push(*id);
                    inputs.push((mesh, batch));
                }
            }
            let prepared = ids.into_iter().zip(plants::build_groups(&inputs)).collect();
            GrassGroups { variants, prepared }
        }
    }

    fn groups(&self, grass: &Grass, focal_px: f32) -> Vec<Vec<Plant>> {
        let mut groups = vec![Vec::new(); self.slots.len()];
        if grass.is_landscape() {
            for detail in grass.details() {
                if let Some(&index) = detail
                    .mesh
                    .as_deref()
                    .and_then(|id| self.detail_ids.get(id))
                {
                    groups[index].push(Plant {
                        root: detail.root,
                        height: detail.height,
                        yaw: detail.yaw,
                    });
                }
            }
            let distant = crate::gate::guard(crate::gate::GRASS_CLUMPS);
            for clump in grass.visible_clumps(focal_px) {
                let tier = usize::from(clump.variant);
                if !distant && (FORMS..MOWN).contains(&tier) {
                    continue;
                }
                let Some(index) = self.variant(tier, clump.mesh.as_deref()) else {
                    continue;
                };
                groups[index].push(Plant {
                    root: clump.root,
                    height: clump.height,
                    yaw: clump.yaw,
                });
            }
        } else {
            for (i, root) in grass
                .batches()
                .flat_map(genos_foliage::strand::Batch::roots)
                .enumerate()
            {
                groups[i % FORMS].push(Plant {
                    root: root.position,
                    height: root.length,
                    yaw: root.uv[0] * 77. + root.uv[1] * 39.,
                });
            }
        }
        groups
    }

    /// Apply groups prepared against this mesh palette and field.
    pub fn install(&mut self, world: &mut World, grass: &Grass, groups: GrassGroups) {
        self.upload(world, &groups.variants, BatchKind::Grass, groups.prepared);
        self.sync(world, grass);
    }

    /// Normalized source for a tree that leaves the instance batch after impact.
    #[must_use]
    pub fn normalized_mesh(&self, id: &str) -> Option<PlantMesh> {
        let source = self.imports.get(self.ids.get(id)?.checked_sub(VARIANTS)?)?;
        Some(PlantMesh {
            vertices: source.vertices.to_vec(),
            normals: source.normals.to_vec(),
            colors: source.colors.to_vec(),
        })
    }

    /// Share upright models across all standing trees. Never apply the grass fade.
    pub fn replant_trees<'a>(
        &mut self,
        world: &mut World,
        trees: impl Iterator<Item = &'a genos_foliage::grass::Clump>,
    ) {
        let mut groups = vec![Vec::new(); self.slots.len()];
        for tree in trees {
            if let Some(&index) = tree.mesh.as_deref().and_then(|id| self.ids.get(id)) {
                groups[index].push(Plant {
                    root: tree.root,
                    height: tree.height,
                    yaw: tree.yaw,
                });
            }
        }
        self.upload(world, &groups, BatchKind::Plant, BTreeMap::new());
        for slots in &self.slots {
            for &object in &slots.objects[..slots.active] {
                world.ensure_tree_shadows(object);
            }
        }
    }

    fn upload(
        &mut self, world: &mut World, groups: &[Vec<Plant>], kind: BatchKind,
        mut prepared: BTreeMap<usize, (super::Bounds, Batch)>,
    ) {
        let mut replacements = Vec::new();
        for (variant, (group, slots)) in groups.iter().zip(&mut self.slots).enumerate() {
            let kind = if variant >= VARIANTS && self.imports[variant - VARIANTS].rigid {
                BatchKind::Rigid
            } else if kind == BatchKind::Grass && variant >= VARIANTS {
                BatchKind::Shrub
            } else if (MOWN..VARIANTS).contains(&variant) {
                BatchKind::Infill
            } else {
                kind
            };
            let batches = group.chunks(usize::from(u16::MAX));
            slots.active = batches.len();
            for (i, batch) in batches.enumerate() {
                if let Some(&object) = slots.objects.get(i) {
                    if let Some(replacement) = prepared.remove(&object) {
                        plants::install(world, object, replacement);
                    } else {
                        replacements.push((object, batch));
                    }
                } else {
                    let mesh = if variant < VARIANTS {
                        tuft(variant)
                    } else {
                        let source = &self.imports[variant - VARIANTS];
                        PlantMesh {
                            vertices: source.vertices.to_vec(),
                            normals: source.normals.to_vec(),
                            colors: source.colors.to_vec(),
                        }
                    };
                    let object = world.add_plants(mesh.vertices, mesh.normals, mesh.colors, batch)
                        .unwrap_or_else(|error| unreachable!("invalid grass batch {i}: {error}"));
                    slots.objects.push(object);
                }
                let super::DrawKind::Mesh {
                    surface: Some(slot),
                    ..
                } = world.objects[slots.objects[i]].kind
                else {
                    unreachable!("grass is an instanced mesh");
                };
                let Some(planted) = world.plants.get_mut(&slot) else {
                    unreachable!("missing planted batch for surface {slot}");
                };
                planted.kind = kind;
            }
            for &object in &slots.objects[slots.active..] {
                world.objects[object].hidden = true;
            }
        }
        plants::replant_groups(world, &replacements);
    }

    pub fn sync(&mut self, world: &mut World, grass: &Grass) {
        let (wind, time) = grass.air();
        world.set_foliage_wind(time, &wind);
        world.grass_cover.air = (wind.velocity != Vec3::ZERO).then(|| BoneDualQuat {
            real: [wind.velocity.x, wind.velocity.y, wind.velocity.z, time],
            dual: [wind.gust, wind.phase(), 0., 0.],
        });
    }

    pub fn set_hidden(&self, world: &mut World, hidden: bool) {
        for slots in &self.slots {
            for &object in &slots.objects[..slots.active] {
                world.objects[object].hidden = hidden;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{budget::FrameMemory, identity_pose, pack::pack_frame};
    use genos_foliage::{grass::Stroke, Wind};
    use genos_scene::{Floor, Scene};

    #[test]
    fn placement_radius_covers_every_builtin_mesh() {
        for variant in 0..VARIANTS {
            let clump = genos_foliage::grass::Clump {
                root: Vec3::ZERO,
                height: 1.,
                yaw: 0.,
                variant: u8::try_from(variant).unwrap(),
                mesh: None,
            };
            let radius = clump.grass_radius().unwrap();
            for [x, _, z] in tuft(variant).vertices {
                assert!(x.hypot(z) + plants::flex(0.) <= radius, "variant {variant}");
            }
        }
    }

    #[test]
    fn grass_fits_the_verge_even_at_full_wind() -> Result<(), String> {
        let source = genos_json::parse(
            r#"{"strokes":[{
            "polygon":[[-8.05,-8],[8,-8],[8,8],[-4.05,8],[-4.05,0],[-8.05,0]],
            "length":[0.08,0.18],"density":225,"width":0.01,"seed":73,
            "mix":[{"mesh":"grass:dense:2","weight":1,"scale":[0.7,1.4]}]
        }]}"#,
        )?;
        let field = Grass::terrain_from_json(&source, Vec3::ZERO, |_, _| Some(0.))?;
        let draw = GrassDraw::default();
        let mut near_edge = false;
        for c in field.clumps() {
            let index = draw
                .variant(usize::from(c.variant), c.mesh.as_deref())
                .unwrap();
            let (sin, cos) = c.yaw.sin_cos();
            let sway = plants::flex(c.height) * c.height;
            for [x, _, z] in tuft(index).vertices {
                let u = c.root.x + (cos * x + sin * z) * c.height;
                let v = c.root.z + (cos * z - sin * x) * c.height;
                near_edge |= v > 0. && u < -3.85;
                for dx in [-sway, sway] {
                    assert!(field.contains_point(0, [u + dx, v]), "{c:?}");
                    assert!(field.contains_point(0, [u, v + dx]), "{c:?}");
                }
            }
        }
        assert!(near_edge);
        Ok(())
    }

    #[test]
    fn tuft_groups_blades_at_several_root_points() {
        for variant in 0..VARIANTS {
            let mesh = tuft(variant);
            // Recover each leaf's ground anchor from the middle of its bottom edge.
            let mut roots = Vec::new();
            for blade in mesh.vertices.chunks_exact(3) {
                let [a, b, tip] = [blade[0], blade[1], blade[2]];
                assert!(a[1] <= 0. && b[1] <= 0. && tip[1] > 0.);
                roots.push([f32::midpoint(a[0], b[0]), f32::midpoint(a[2], b[2])]);
            }
            let distance = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
            let radius = roots
                .iter()
                .map(|&p| distance(p, [0.; 2]))
                .fold(0., f32::max);
            // At least two separated crowns must each carry a fan of leaves.
            // Keep the actual number of crowns and leaves species-specific.
            let fans: Vec<_> = roots
                .iter()
                .copied()
                .filter(|&p| {
                    roots
                        .iter()
                        .filter(|&&q| distance(p, q) < radius * 0.15)
                        .count()
                        >= 2
                })
                .collect();
            assert!(
                fans.iter()
                    .any(|&p| fans.iter().any(|&q| distance(p, q) > radius)),
                "variant {variant} lost its grouped roots"
            );
        }
    }

    #[test]
    fn clumps_reuse_geometry_across_edits_and_wind_ticks() -> Result<(), String> {
        let mut world = World::from_scene(Scene::empty(Floor {
            position: Vec3::ZERO,
            half_x: 80.,
            half_z: 80.,
            color: [0.; 3],
        }));
        let mut field = Grass::landscape(Vec3::ZERO);
        field.apply(
            Stroke {
                center: [0.; 2],
                radius: 32.,
                density: 100,
                length: [0.12, 0.28],
                width: 0.015,
                seed: 31,
            },
            |_, _| Some(0.),
        )?;
        let count = field.clumps().count();
        assert!(count > 4000);
        let mut draw = GrassDraw::new(&mut world, &field);
        let objects = world.objects.len();
        assert_eq!(world.plants.len(), FORMS);
        assert_eq!(
            world
                .plants
                .values()
                .map(|b| b.members.len())
                .sum::<usize>(),
            count
        );
        let mut view = identity_pose();
        view[0] = 0.01;
        view[10] = 0.005;
        view[14] = 0.5;
        let mut memory = FrameMemory::default();
        let mut samples = |world: &World| pack_frame(world, &view, [0.; 3], &mut memory).bones;
        let still = samples(&world);
        assert_eq!(still.len(), count);
        field.step(0.2, 0.1, &Wind::new(Vec3::X * 6.0, 0.8, 42), &[]);
        draw.sync(&mut world, &field);
        let moving = samples(&world);
        assert_ne!(moving, still);
        draw.set_hidden(&mut world, true);
        assert!(samples(&world).is_empty());
        draw.replant(&mut world, &Grass::default());
        draw.replant(&mut world, &field);
        assert_eq!(world.objects.len(), objects);
        assert_eq!(samples(&world), moving);

        let prepare = draw.preparer(&world);
        field.follow(Vec3::new(68., 1., 0.), |_, _| Some(0.))?;
        let next = prepare(&field, world.vegetation_focal_px);
        field.step(0.2, 0.3, &Wind::new(Vec3::Z * 5., 0.6, 13), &[]);
        draw.install(&mut world, &field, next);
        let predicted = samples(&world);
        assert!(!predicted.is_empty());
        assert_ne!(predicted, moving);
        draw.replant(&mut world, &field);
        assert_eq!(predicted, samples(&world));
        Ok(())
    }

    #[test]
    fn weighted_mesh_selection_reuses_grounded_assets_and_ignores_missing_ids() -> Result<(), String>
    {
        let mut field = Grass::landscape(Vec3::ZERO);
        field.apply_mix(
            Stroke {
                center: [0.; 2],
                radius: 12.,
                density: 110,
                length: [0.2, 0.3],
                width: 0.01,
                seed: 14,
            },
            vec![
                ("fern".into(), 40),
                ("grass:3".into(), 40),
                ("missing".into(), 20),
            ],
            |_, _| Some(2.),
        )?;
        let mut draw = GrassDraw::default();
        let mut world = World::from_scene(Scene::empty(Floor {
            position: Vec3::ZERO,
            half_x: 40.,
            half_z: 40.,
            color: [0.; 3],
        }));
        draw.register_mesh(
            "fern",
            PlantMesh {
                vertices: vec![[-1., 3., 0.], [1., 3., 0.], [0., 5., 0.]],
                normals: vec![[0., 0., 1.]; 3],
                colors: vec![[0., 1., 0.]; 3],
            },
        )?;
        draw.replant(&mut world, &field);
        assert_eq!(world.plants.len(), 2);
        for (id, index) in [("fern", VARIANTS), ("grass:3", MOWN + 3)] {
            let object = &world.objects[draw.slots[index].objects[0]];
            let super::super::DrawKind::Mesh {
                vertices,
                surface: Some(slot),
                ..
            } = &object.kind
            else {
                panic!("expected planted mesh")
            };
            let expected = field
                .clumps()
                .filter(|c| c.mesh.as_deref() == Some(id))
                .collect::<Vec<_>>();
            let batch = &world.plants[slot];
            assert_eq!(batch.members.len(), expected.len());
            assert_eq!(
                batch.kind,
                if id == "fern" {
                    BatchKind::Shrub
                } else {
                    BatchKind::Infill
                }
            );
            if id == "fern" {
                assert_eq!(
                    &vertices[..],
                    &[[-0.5, 0., 0.], [0.5, 0., 0.], [0., 1., 0.]]
                );
                for (placement, c) in batch.iter().zip(expected) {
                    assert_eq!(placement.record.real, [c.root.x, 2., c.root.z, c.height]);
                }
            }
        }
        let count = world.objects.len();
        draw.replant(&mut world, &field);
        assert_eq!(world.objects.len(), count);
        draw.reset_slots();
        assert!(draw.has_mesh("fern") && draw.has_mesh("grass:3"));
        assert!(draw.slots.iter().all(|s| s.objects.is_empty()));
        Ok(())
    }

    #[test]
    fn terrain_details_keep_their_buried_base_and_stay_still_in_wind() -> Result<(), String> {
        let paint = genos_json::parse(
            r#"{
            "terrains":{"Soil":{"ground":"dirt","coverage":0,"detail":{"density":4,
                "mix":[{"mesh":"chip.glb","weight":1,"scale":[0.125,0.125]}]}}},
            "templates":{"Path":[{"terrain":"Soil","weight":1,"clump":[1,1]}]},
            "strokes":[{"template":"Path","center":[0,0],"radius":4,"density":100,
                "length":[0.1,0.2],"width":0.01,"seed":1}]
        }"#,
        )?;
        let field = Grass::terrain_from_json(&paint, Vec3::ZERO, |_, _| Some(0.))?;
        let mut world = World::from_scene(Scene::empty(Floor {
            position: Vec3::ZERO,
            half_x: 8.,
            half_z: 8.,
            color: [0.; 3],
        }));
        let mut draw = GrassDraw::default();
        draw.load_details(field.detail_meshes(), |id| {
            assert_eq!(id, "chip.glb");
            Ok(PlantMesh {
                vertices: vec![[-2., -1., 0.], [2., -1., 0.], [0., 3., 0.]],
                normals: vec![[0., 0., 1.]; 3],
                colors: vec![[1.; 3]; 3],
            })
        })?;
        draw.replant(&mut world, &field);
        let mut view = identity_pose();
        view[0] = 0.1;
        view[10] = 0.05;
        view[14] = 0.5;
        world.set_plant_wind(2., 1.);
        let mut memory = FrameMemory::default();
        let frame = pack_frame(&world, &view, [0.; 3], &mut memory);
        assert!(!frame.bones.is_empty());
        assert_eq!(frame.bones.len(), field.details().count());
        for record in &frame.bones {
            assert_eq!(record.real[3], 0.125);
            assert_eq!(record.dual[2..], [0., 0.]);
        }
        let batch = world.plants.values().next().unwrap();
        let bounds = batch.iter().next().unwrap().bounds;
        assert_eq!(bounds.center[1] - bounds.half[1], -0.03125);
        Ok(())
    }
}

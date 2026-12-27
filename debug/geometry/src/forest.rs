use super::{ridge::ground, shrubs::bush, Layout};
use genos_foliage::catalogue::{GRASSES, RECIPES, SHRUBS, TREES};
use genos_foliage::grass::{Grass, Stroke};
use genos_json::{array, object};
use genos_math::Vec3;
use genos_render::foliage::{Plant, PlantLods, PlantMesh};
use genos_render::{foliage::GrassDraw, identity_pose, Bounds, DrawKind, Object, Surface, World};
use std::f32::consts::TAU;

pub(super) struct Seed(pub(super) u32);
impl Seed {
    pub(super) fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let [_, _, a, b] = self.0.to_le_bytes();
        f32::from(u16::from_le_bytes([a, b])) / 65536.
    }
}

fn pine(root: Vec3, height: f32, seed: u32, emit: &mut impl FnMut([Vec3; 3], [f32; 3])) {
    let mut rng = Seed(seed);
    let up = Vec3::Y * height;
    let girth = height * (0.20 + 0.13 * rng.next());
    let hue = rng.next();
    let pigment = Vec3::new(
        0.023 + 0.040 * hue,
        0.074 + 0.062 * hue,
        0.031 + 0.015 * rng.next(),
    ) * (0.68 + 0.58 * rng.next());
    let start = rng.next() * TAU;
    let radial = |angle: f32| Vec3::new(angle.cos(), 0., angle.sin());
    for edge in 0..5u8 {
        let base = root - up * 0.04;
        let point = |n: u8| radial(start + f32::from(n) * TAU / 5.) * height * 0.015;
        let a = point(edge);
        let b = point(edge + 1);
        let high = root + up * 0.82;
        let wood = [0.097, 0.052, 0.024];
        emit([base + a, base + b, high + a * 0.29], wood);
        emit([high + a * 0.29, base + b, high + b * 0.29], wood);
    }
    let trunk_fraction = 0.13 + 0.29 * rng.next();
    let shape = 0.60 + 0.65 * rng.next();
    for i in 0..36u8 {
        let t = (f32::from(i) + rng.next() * 0.7) / 36.;
        let base = root + up * (trunk_fraction + (1. - trunk_fraction) * t);
        let out = radial(start + f32::from(i) * 2.4 + rng.next() * 0.46);
        let fan = girth * (1. - t).powf(shape) * (0.68 + 0.62 * rng.next());
        let side = out.cross(Vec3::Y) * fan;
        let tip = base + out * fan - up * ((1. - t) * (0.04 + 0.11 * rng.next()));
        let ridge = base.lerp(tip, 0.46) + up * (0.04 + 0.054 * (1. - t));
        let apex = base + up * (1. - trunk_fraction) * (1. - t).min(0.18);
        let green = pigment * (0.39 + 0.72 * t + 0.48 * rng.next());
        for sign in [-1., 1.] {
            let wing = side * (sign * (0.22 + 0.30 * rng.next()));
            let corner = base.lerp(tip, 0.67) + wing - up * (0.05 * (1. - t));
            let rgb = [green.x, green.y, green.z];
            emit([apex, corner, ridge], rgb);
            emit([corner, ridge, tip], rgb);
        }
    }
}
#[derive(Default)]
pub(super) struct Stand {
    pub(super) vertices: Vec<[f32; 3]>,
    pub(super) normals: Vec<[f32; 3]>,
    pub(super) colors: Vec<[f32; 3]>,
    trees: usize,
    bushes: usize,
}
impl Stand {
    fn triangle(&mut self, [a, b, c]: [Vec3; 3], color: [f32; 3]) {
        let n = (b - a).cross(c - a).normalize();
        let n = Vec3::new(n.x, 0.45 + n.y.abs(), n.z).normalize();
        for p in [a, b, c] {
            self.vertices.push([p.x, p.y, p.z]);
            self.normals.push([n.x, n.y, n.z]);
            self.colors.push(color);
        }
    }
    fn finish(self, world: &mut World, surface: usize, inventory: &mut Inventory) {
        if self.vertices.is_empty() {
            return;
        }
        let mut lo = [f32::MAX; 3];
        let mut hi = [f32::MIN; 3];
        for p in &self.vertices {
            for i in 0..3 {
                lo[i] = lo[i].min(p[i]);
                hi[i] = hi[i].max(p[i]);
            }
        }
        let center = std::array::from_fn(|i| f32::midpoint(lo[i], hi[i]));
        let half = std::array::from_fn(|i| (hi[i] - lo[i]) * 0.5);
        inventory.stands.push(Counts {
            variant: None,
            extra: [0; 4],
            lod: None,
            index: world.objects.len(),
            trees: self.trees,
            bushes: self.bushes,
            clumps: 0,
            triangles: self.vertices.len() / 3,
        });
        world.objects.push(Object {
            hidden: false,
            affects_light: false,
            bounds: Bounds { center, half },
            kind: DrawKind::Mesh {
                vertices: self.vertices.into(),
                normals: self.normals.into(),
                colors: self.colors.into(),
                texcoords: Default::default(),
                pose: identity_pose(),
                color: [1.; 3],
                emission: [0.; 3],
                surface: Some(surface),
            },
        });
    }
}

pub struct Counts {
    pub variant: Option<usize>,
    pub extra: [usize; 4],
    pub lod: Option<PlantLods>,
    pub index: usize,
    pub trees: usize,
    pub bushes: usize,
    pub clumps: usize,
    pub triangles: usize,
}
impl Counts {
    pub fn levels<'a>(&self, world: &'a World) -> impl Iterator<Item = (usize, usize)> + 'a {
        let indices = self.lod.as_ref().map(PlantLods::objects);
        let first = (self.index, self.stored_triangles());
        std::iter::once(first).chain(indices.into_iter().flatten().skip(1).map(move |index| {
            let DrawKind::Mesh { vertices, .. } = &world.objects[index].kind else {
                unreachable!("plant mesh")
            };
            (index, vertices.len() / 3)
        }))
    }

    pub fn instances(&self) -> usize {
        if self.variant.is_some() {
            self.trees + self.bushes + self.clumps
        } else {
            1
        }
    }
    pub fn stored_triangles(&self) -> usize {
        self.triangles / self.instances()
    }
}
#[derive(Default)]
pub struct Inventory {
    pub layout: Layout,
    pub stands: Vec<Counts>,
    pub grass: Option<(Grass, GrassDraw)>,
}

struct Site {
    root: Vec3,
    height: f32,
    seed: u32,
    tree: bool,
}
impl Site {
    fn emit(&self, stand: &mut Stand) {
        let mut emit = |p, c| stand.triangle(p, c);
        if self.tree {
            pine(self.root, self.height, self.seed, &mut emit);
            stand.trees += 1;
        } else {
            bush(self.root, self.height, self.seed, &mut emit);
            stand.bushes += 1;
        }
    }
    fn place(&self, batches: &mut [Vec<Plant>]) {
        let mut rng = Seed(self.seed.rotate_left(11));
        let yaw = rng.next() * TAU;
        let id = usize::from(rng.0.to_le_bytes()[0]);
        let batch = if self.tree {
            TREES.start + id % TREES.len()
        } else {
            SHRUBS.start + id % SHRUBS.len()
        };
        batches[batch].push(Plant {
            root: self.root,
            height: self.height,
            yaw,
        });
    }
}

pub(super) fn add_batches(
    world: &mut World,
    inventory: &mut Inventory,
    batches: Vec<Vec<Plant>>,
    screen: bool,
    flora: super::Flora,
) -> Result<(), String> {
    for (i, plants) in batches.into_iter().enumerate() {
        if plants.is_empty() {
            continue;
        }
        let tree = TREES.contains(&i);
        let recipe = RECIPES[i];
        let mut extra = [0; 4];
        let (index, triangles, lod) = if screen {
            let plant = recipe.generate();
            use genos_foliage::procedural::PlantKind;
            let pixels = match recipe.kind {
                PlantKind::Fir | PlantKind::Broadleaf => [900., 132., 52.],
                PlantKind::Shrub => [360., 95., 32.],
                PlantKind::Grass => [160., 52., 17.],
            };
            let errors = [0., 1. / pixels[0], 1. / pixels[1], 1. / pixels[2]];
            let (lod, triangles) = if flora.paired && i < GRASSES.start {
                use genos_foliage::procedural::Detail;
                let first = if flora.economy {
                    Detail::Economy
                } else {
                    Detail::Source
                };
                let parts = |level| plant.branch_parts(level).ok_or("missing woody branches");
                let levels = [
                    parts(first)?,
                    parts(Detail::Near)?,
                    parts(Detail::Middle)?,
                    parts(Detail::Far)?,
                ];
                extra = levels.each_ref().map(|[_, _, b]| b.vertices.len() / 3);
                let triangles = levels[0].iter().map(|part| part.vertices.len() / 3).sum();
                let choices = plants
                    .iter()
                    .map(|p| {
                        let key =
                            p.root.x.to_bits().rotate_left(13) ^ p.root.z.to_bits() ^ recipe.seed;
                        key.wrapping_mul(0x9e37_79b9) >> 31 == 1
                    })
                    .collect::<Vec<_>>();
                (
                    PlantLods::add_branched(world, levels, &plants, &choices, errors)?,
                    triangles,
                )
            } else {
                let meshes = if flora.economy {
                    plant.economy_levels()
                } else {
                    plant.levels()
                }
                .map(|mesh| PlantMesh {
                    vertices: mesh.vertices,
                    normals: mesh.normals,
                    colors: mesh.colors,
                });
                let triangles = meshes[0].vertices.len() / 3;
                (PlantLods::add(world, meshes, &plants, errors)?, triangles)
            };
            let index = lod.objects()[0];
            (index, triangles, Some(lod))
        } else {
            let mut mesh = Stand::default();
            if inventory.layout.detailed() {
                use genos_foliage::procedural::Detail;
                let source = recipe.generate().mesh(if flora.economy {
                    Detail::Economy
                } else {
                    Detail::Source
                });
                mesh.vertices = source.vertices;
                mesh.normals = source.normals;
                mesh.colors = source.colors;
            } else {
                Site {
                    root: Vec3::ZERO,
                    height: 1.,
                    seed: recipe.seed,
                    tree,
                }
                .emit(&mut mesh);
            }
            let triangles = mesh.vertices.len() / 3;
            let index = world.add_plants(mesh.vertices, mesh.normals, mesh.colors, &plants)?;
            (index, triangles, None)
        };
        inventory.stands.push(Counts {
            variant: Some(i),
            extra,
            lod,
            index,
            trees: if tree { plants.len() } else { 0 },
            bushes: if SHRUBS.contains(&i) { plants.len() } else { 0 },
            clumps: if GRASSES.contains(&i) {
                plants.len()
            } else {
                0
            },
            triangles: triangles * plants.len(),
        });
    }
    Ok(())
}

fn populate(put: &mut impl FnMut(Site), x: f32, z: f32, spacing: f32, density: u8, rng: &mut Seed) {
    let trail = (x - 0.9 * (z * 0.21).sin()).abs();
    let within_pass = z > -7. && z < 160.;
    let cover = (0.014 * x + 0.021 * z).sin()
        + (0.035 * x - 0.023 * z).cos()
        + (0.009 * x - 0.013 * z).sin();
    let level = ground(x, z);
    if level > 520. + cover * 28. {
        return;
    }
    let height = (spacing * 1.36 + 5.) * (0.75 + 0.65 * rng.next());
    let radius = height * 0.29;
    let gap = if z > 100. {
        (150. - z).max(0.) * 0.23
    } else {
        3.
    };
    let open = within_pass && (trail < radius + 1.4 || x.abs() < gap + radius);
    let threshold = f32::from(density) * 0.01;
    if !open && rng.next() < threshold * (0.81 + 0.13 * cover).clamp(0.27, 1.) {
        put(Site {
            root: Vec3::new(x, level, z),
            height,
            seed: rng.0,
            tree: true,
        });
    }
    let attempts = if z > -60. && x.abs() < 60. { 7 } else { 1 };
    for _ in 0..attempts {
        let bx = x + spacing * (rng.next() - 0.5);
        let bz = z + spacing * (rng.next() - 0.5);
        let size = 0.55 + 1.58 * rng.next();
        if within_pass && bx.abs() < size + 1.2 {
            continue;
        }
        if rng.next() < threshold * (0.39 + 0.12 * cover) {
            put(Site {
                root: Vec3::new(bx, ground(bx, bz) - 0.04, bz),
                height: size,
                seed: rng.0,
                tree: false,
            });
        }
    }
}

pub fn plant(
    world: &mut World,
    density: u8,
    layout: Layout,
    screen: bool,
    flora: super::Flora,
) -> Result<Inventory, String> {
    let instanced = layout.batched();
    let mut inventory = Inventory {
        layout,
        ..Inventory::default()
    };
    if density == 0 && !layout.detailed() {
        return Ok(inventory);
    }
    let surface = world.surfaces.len();
    if !instanced {
        world.surfaces.push(Surface {
            two_sided: true,
            roughness: 0.9,
            ..Surface::default()
        });
    }
    let mut batches = vec![Vec::new(); GRASSES.start];
    if layout.detailed() {
        super::flora::specimens(&mut batches, density, layout == Layout::Nursery);
        if layout == Layout::Nursery || density == 0 {
            add_batches(world, &mut inventory, batches, screen, flora)?;
            return Ok(inventory);
        }
    }
    let mut placement = Seed(0xbef0_2026);
    for (back, spacing, rows, side, offset) in [
        (160., 5., 10i16, 5i16, 2),
        (-240., 10., 7, 8, 7),
        (-800., 20., 12, 12, 8),
    ] {
        for row in 0..rows {
            // Widen each band beyond the panorama, including the benchmark pan.
            let side = side.max(row + offset);
            for col in -side..side {
                let mut stand = Stand::default();
                for i in 0..8i16 {
                    for j in 0..8i16 {
                        let x = (f32::from(col * 8 + i) + 0.08 + placement.next() * 0.84) * spacing;
                        let z = back
                            - (f32::from(row * 8 + j) + 0.08 + placement.next() * 0.84) * spacing;
                        let mut rng = Seed(placement.0.rotate_left(13));
                        populate(
                            &mut |site| {
                                if instanced {
                                    site.place(&mut batches);
                                } else {
                                    site.emit(&mut stand);
                                }
                            },
                            x,
                            z,
                            spacing,
                            density,
                            &mut rng,
                        );
                    }
                }
                stand.finish(world, surface, &mut inventory);
            }
        }
    }
    if layout == Layout::Botanical {
        super::flora::mountain(&mut batches, density);
    }
    if instanced {
        add_batches(world, &mut inventory, batches, screen, flora)?;
    }
    Ok(inventory)
}

fn terrain(x: f32, z: f32) -> Option<f32> {
    if x.abs() > 4096. || !(-4096.0..=160.).contains(&z) {
        return None;
    }
    let y = ground(x, z);
    (y < 510.).then_some(y)
}

impl Inventory {
    pub fn focus(&mut self, world: &mut World, eye: Vec3, density: u8) -> Result<usize, String> {
        if density == 0 {
            return Ok(0);
        }
        if let Some((grass, draw)) = &mut self.grass {
            if grass.follow(eye, terrain)? {
                draw.replant(world, grass);
            }
            return Ok(grass.root_count());
        }
        let stroke = Stroke {
            center: [0., -1200.],
            radius: 3600.,
            density: u32::from(density) * 2,
            length: [0.14, 0.46],
            width: 0.016,
            seed: 733,
        };
        let mut strokes = vec![stroke.to_json()];
        for i in -16..=320i16 {
            let z = f32::from(i) * 0.5;
            strokes.push(
                Stroke {
                    center: [0.53 * (z * 0.21).sin(), z],
                    radius: 1.14 + 0.18 * (z * 0.42).sin() + 0.08 * (z * 1.75).cos(),
                    density: 0,
                    ..stroke
                }
                .to_json(),
            );
        }
        let grass =
            Grass::landscape_from_json(&object([("strokes", array(strokes))]), eye, terrain)?;
        world.set_grass_cover(grass.strokes());
        let draw = GrassDraw::new(world, &grass);
        let roots = grass.root_count();
        self.grass = Some((grass, draw));
        Ok(roots)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_band_supports_both_layers_and_preserves_sites_at_lower_density() {
        for (z, spacing) in [(55., 5.), (-460., 10.), (-1600., 20.)] {
            let sample = |density| {
                let mut stand = Stand::default();
                for i in 1..=48u16 {
                    populate(
                        &mut |site| site.emit(&mut stand),
                        30. + f32::from(i) * spacing,
                        z,
                        spacing,
                        density,
                        &mut Seed(u32::from(i) * 4789),
                    );
                }
                stand
            };
            let sparse = sample(35);
            let dense = sample(100);
            assert!(sparse.trees > 0 && sparse.bushes > 0);
            assert!(dense.trees > sparse.trees && dense.bushes > sparse.bushes);
            let mut vertices = dense.vertices.iter();
            assert!(sparse
                .vertices
                .iter()
                .all(|v| vertices.any(|p| p.map(f32::to_bits) == v.map(f32::to_bits))));
            assert!(dense.normals.iter().flatten().all(|n| n.is_finite()));
        }
    }

    #[test]
    fn grass_follows_camera_cuts_and_returns_to_the_same_planting() -> Result<(), String> {
        let mut world = crate::optic::dark_world();
        let mut plants = Inventory::default();
        let eye = Vec3::new(0., 6., 150.);
        let roots = plants.focus(&mut world, eye, 100)?;
        assert!(roots > 0);
        assert!(plants.focus(&mut world, Vec3::new(0., 235., -815.), 100)? > 0);
        assert_eq!(plants.focus(&mut world, eye, 100)?, roots);
        Ok(())
    }

    #[test]
    fn full_forest_reuses_fifty_meshes_and_fits_the_original_budget() -> Result<(), String> {
        use genos_render::{pack_frame, FrameMemory};
        let mut world = crate::optic::dark_world();
        let original = world.objects.len();
        let mark = world.mark_surfaces();
        let forest = plant(
            &mut world,
            100,
            Layout::Instanced,
            false,
            crate::Flora::default(),
        )?;
        let stands = &forest.stands;
        assert_eq!(stands.len(), 50);
        assert_eq!(stands.iter().filter(|s| s.trees > 0).count(), 20);
        assert_eq!(stands.iter().map(|s| s.trees).sum::<usize>(), 31_077);
        assert_eq!(stands.iter().map(|s| s.bushes).sum::<usize>(), 17_540);
        let entry = crate::parse_path(&crate::scenes_dir().join("geometry/forest.scene"))?;
        let mut memory = FrameMemory::with_limit(64 << 20);
        let mut visible = Vec::new();
        for name in ["mountain", "mountain-scope", "mountain-detail", "ridge"] {
            let camera = crate::view(entry.checkpoint(name).ok_or("missing checkpoint")?, 8);
            let eye = camera.position;
            let vp = genos_scene::view_proj(&camera, 16. / 9.);
            memory.begin_frame();
            let pack = pack_frame(&world, &vp, [eye.x, eye.y, eye.z], &mut memory);
            let counts = pack
                .draw_object
                .iter()
                .zip(&pack.draw_skin)
                .filter(|(index, _)| **index >= original)
                .map(|(_, range)| range.1)
                .collect::<Vec<_>>();
            assert_eq!(counts.len(), 50);
            visible.push(counts.iter().sum::<u32>());
        }
        assert_eq!(visible[0], visible[1]);
        assert!(visible[2] < visible[0] && visible[0] < visible[3]);
        assert!(visible[3] > 40_000);
        world.objects.truncate(original);
        world.restore_surfaces(mark);
        assert!(plant(
            &mut world,
            0,
            Layout::Instanced,
            false,
            crate::Flora::default()
        )?
        .stands
        .is_empty());
        assert_eq!(world.objects.len(), original);
        Ok(())
    }

    #[test]
    fn empty_space_between_placements_is_not_a_missing_draw() -> Result<(), String> {
        let mut world = crate::optic::dark_world();
        let side = |x| Plant {
            root: Vec3::new(x, 0., 0.5),
            height: 1.,
            yaw: 0.,
        };
        let index = world.add_plants(
            vec![[0.; 3], [0., 1., 0.], [0.25, 0., 0.]],
            vec![[0., 0., 1.]; 3],
            vec![[1.; 3]; 3],
            &[side(-10.), side(10.)],
        )?;
        let object = &world.objects[index];
        let vp = identity_pose();
        assert!(genos_render::in_view(&vp, object.bounds));
        assert!(!world.object_in_view(object, &vp));
        let mut shifted = vp;
        shifted[12] = -10.;
        assert!(world.object_in_view(object, &shifted));
        Ok(())
    }
}

#[test]
fn scope_promotes_only_the_target_and_keeps_each_placement_once() -> Result<(), String> {
    use genos_render::{pack_frame, FrameMemory};
    let mut world = crate::optic::dark_world();
    let mut camera = genos_scene::Camera::new(0., 0., 0.);
    camera.view_tan = 0.5;
    let plants = [0., 30.].map(|x| Plant {
        root: Vec3::new(x, 0., -100.),
        height: 4.,
        yaw: 0.,
    });
    let meshes = std::array::from_fn(|_| PlantMesh {
        vertices: vec![[-0.1, 0., 0.], [0.1, 0., 0.], [0., 1., 0.]],
        normals: vec![[0., 0., 1.]; 3],
        colors: vec![[1.; 3]; 3],
    });
    let mut lod = PlantLods::add(&mut world, meshes, &plants, [0., 0.01, 0.02, 0.05])?;
    let scope = crate::benchmark_scope(8);
    let mut memory = FrameMemory::with_limit(1 << 20);
    for (lens, height, expected) in [
        (None, 1000, [2, 2]),
        (Some(&scope), 1000, [0, 2]),
        (None, 1000, [2, 2]),
        (None, 2000, [1, 1]),
    ] {
        lod.select(&mut world, &camera, height, lens, false)?;
        memory.begin_frame();
        let pack = pack_frame(
            &world,
            &genos_scene::view_proj(&camera, 1.),
            [0., camera.position.y, 0.],
            &mut memory,
        );
        let mut levels = Vec::new();
        for (&object, &(base, count)) in pack.draw_object.iter().zip(&pack.draw_skin) {
            for offset in base..base + count {
                let x = pack.bones[usize::try_from(offset).map_err(|e| e.to_string())?].real[0];
                levels.push((x, object));
            }
        }
        levels.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert_eq!(
            levels,
            [
                (0., lod.objects()[expected[0]]),
                (30., lod.objects()[expected[1]])
            ]
        );
    }
    Ok(())
}

#[test]
fn grouped_lod_matches_each_plant_through_aim_and_zoom_changes() -> Result<(), String> {
    use genos_render::{foliage::PlantCulling, pack_frame, FrameMemory};
    let plants: Vec<_> = (0..2048_u16)
        .map(|id| Plant {
            root: Vec3::new(
                f32::from(id % 64) - 32.,
                0.,
                -10. - 25. * f32::from(id / 64),
            ),
            height: 0.3 + 0.25 * f32::from(id % 13),
            yaw: 0.,
        })
        .collect();
    let build = |policy| -> Result<_, String> {
        let mut world = crate::optic::dark_world();
        world.plant_culling = policy;
        let meshes = std::array::from_fn(|_| PlantMesh {
            vertices: vec![[-0.1, 0., 0.], [0.1, 0., 0.], [0., 1., 0.]],
            normals: vec![[0., 0., 1.]; 3],
            colors: vec![[1.; 3]; 3],
        });
        let lod = PlantLods::add(&mut world, meshes, &plants, [0., 0.005, 0.015, 0.04])?;
        Ok((world, lod))
    };
    let mut linear = build(PlantCulling::Linear)?;
    let mut grouped = build(PlantCulling::Hierarchy)?;
    let mut camera = genos_scene::Camera::new(0., 0., 0.);
    for (step, zoom) in [1, 8, 16, 64, 8, 1, 32, 1].into_iter().enumerate() {
        let scope = (zoom > 1).then(|| crate::benchmark_scope(zoom));
        camera.yaw += 0.012;
        camera.position.z -= 7.;
        let compare = |(world, lod): &mut (World, PlantLods)| -> Result<_, String> {
            world.set_plant_wind(2., 1.);
            lod.select(world, &camera, 1440, scope.as_ref(), step == 0)?;
            let mut memory = FrameMemory::with_limit(1 << 20);
            memory.begin_frame();
            let pack = pack_frame(
                world,
                &genos_scene::view_proj(&camera, 1.6),
                [0., camera.position.y, camera.position.z],
                &mut memory,
            );
            Ok((pack.draw_object, pack.draw_skin, pack.bones))
        };
        assert_eq!(compare(&mut linear)?, compare(&mut grouped)?, "step {step}");
    }
    Ok(())
}

//! One spatial index over the paint history, shared by all visible terrain
//! draws. New paint wins even where discs on opposite sides of a split overlap.

mod deposits;
mod material_cache;
mod runoff;
use super::{BoneDualQuat, Bounds, World};
use genos_foliage::grass::{EdgePattern, Grass, Ground, Stroke, TerrainLayer};
use genos_math::{f32_from_f64, floor_i32};
use std::{collections::HashSet, sync::Arc};

#[derive(Clone, Debug, Default)]
pub(crate) struct GrassCover {
    pub(crate) air: Option<BoneDualQuat>,
    pub(crate) nodes: Arc<[BoneDualQuat]>,
    extent: [f32; 4],
    catchment: Option<[i32; 2]>,
}

impl World {
    /// Replace the ground cover on every terrain surface. Pass an empty
    /// history to clear it, for example when switching floors.
    pub fn set_grass_cover(&mut self, strokes: &[Stroke]) {
        self.set_cover(strokes, None);
    }

    /// Use the full paint history, including the material beneath each brush.
    pub fn set_painted_cover(&mut self, grass: &Grass) {
        self.set_cover(grass.strokes(), Some(grass));
    }

    fn set_cover(&mut self, strokes: &[Stroke], grass: Option<&Grass>) {
        let air = self.grass_cover.air;
        self.grass_cover = if crate::gate::guard(crate::gate::GRASS_COVER) {
            GrassCover::new(strokes, grass)
        } else {
            GrassCover::default()
        };
        self.grass_cover.air = air;
    }
}

impl GrassCover {
    fn new(strokes: &[Stroke], grass: Option<&Grass>) -> Self {
        let mut seen = HashSet::new();
        let mut discs: Vec<_> = strokes
            .iter()
            .enumerate()
            .rev()
            .filter(|(id, _)| !grass.is_some_and(|g| g.is_plant_layer(*id)))
            // Polygons can have identical bounding circles but different footprints.
            .filter(|(i, s)| {
                grass.and_then(|g| g.polygon(*i)).is_some()
                    || seen.insert([s.center[0], s.center[1], s.radius].map(f32::to_bits))
            })
            .map(|(i, stroke)| Disc {
                rank: index(i + 1),
                grass,
                polygon: grass.and_then(|g| g.polygon(i)),
                stroke,
            })
            .collect();
        if !discs.iter().any(|d| d.stroke.density > 0) {
            return Self::default();
        }
        let mut nodes = Vec::with_capacity(discs.len() * 2 - 1);
        let extent = write_tree(&mut discs, &mut nodes);
        if let Some(field) = grass {
            deposits::append(field, &mut nodes);
        }
        Self {
            extent,
            air: None,
            nodes: nodes.into(),
            catchment: None,
        }
    }

    pub(crate) fn for_patch(&self, bounds: &Bounds) -> Option<&[BoneDualQuat]> {
        let [left, back, right, front] = self.extent;
        let [x, _, z] = bounds.center;
        let [w, _, h] = bounds.half;
        (!self.nodes.is_empty()
            && x + w >= left
            && x - w <= right
            && z + h >= back
            && z - h <= front)
            .then_some(&self.nodes)
    }
}

struct Disc<'a> {
    rank: u32,
    grass: Option<&'a Grass>,
    stroke: &'a Stroke,
    polygon: Option<&'a [[f32; 2]]>,
}

// Expected occupancy when individual crowns are too small to resolve.
// Approximate the projected area of each class at full planting density.
// Tree candidates occupy a 7 m grid, shrubs use two candidates per m²,
// and a clipped lawn uses an additional dense layer of overlapping tufts.
fn canopy(stroke: &Stroke, layers: [[f32; 2]; 2], grass_density: Option<f32>) -> [u8; 3] {
    if stroke.density == 0 {
        return [0; 3];
    }
    let [shrubs, trees] = layers;
    let occupancy = |area: f64| {
        let covered = 1. - (-area).exp();
        u8::try_from(floor_i32(covered * 255. + 0.5)).unwrap_or_default()
    };
    let crowns = |[cover, weighted_height]: [f32; 2], per_m2: f64| {
        if cover <= 0. {
            return 0;
        }
        let height = f64::from(weighted_height / cover);
        occupancy(f64::from(cover) * per_m2 * height.powi(2))
    };
    let lawn = if stroke.length[1] < 0.35 {
        let density = f64::from(stroke.density);
        let woody = f64::from(shrubs[0] + trees[0]) / (density / 225.).min(1.);
        let turf = grass_density.map_or_else(|| (1. - woody).max(0.), f64::from);
        occupancy(turf * (density / 110.).min(1.) * 2.5)
    } else {
        0
    };
    [lawn, crowns(shrubs, 2.), crowns(trees, 1. / 49.)]
}

fn index(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

// One row of directed edge rules per terrain. The shader reads the row of
// the winning layer and the columns of its neighbours, in template order.
fn edge_row(layer: &TerrainLayer, count: usize) -> BoneDualQuat {
    let mut packed = [0u32; 8];
    for neighbor in 0..count {
        let edge = layer.edge(neighbor);
        let pattern = match edge.pattern {
            EdgePattern::Smooth => 0,
            EdgePattern::Broken => 1,
            EdgePattern::Dirty => 2,
            EdgePattern::Patches => 3,
        };
        let width =
            u32::try_from(floor_i32(f64::from(edge.blend) * 16383. + 0.5)).unwrap_or_default();
        packed[neighbor / 2] |= (width | (pattern << 14)) << ((neighbor % 2) * 16);
    }
    BoneDualQuat {
        real: std::array::from_fn(|i| f32::from_bits(packed[i])),
        dual: std::array::from_fn(|i| f32::from_bits(packed[i + 4])),
    }
}

fn linear_channel(value: u8) -> f32 {
    let x = f32::from(value) / 255.;
    if x <= 0.04045 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
}

fn write_ground(d: &Disc<'_>, nodes: &mut Vec<BoneDualQuat>) -> (f32, u32) {
    // Terrain layers follow any polygon edges. Their count replaces the
    // single material when bit 1 is set, keeping plain brushes one record.
    let mut material = 0.;
    let mut flags = u8::from(d.polygon.is_some());
    let mut projected = [0; 3];

    let id = usize::try_from(d.rank - 1).unwrap_or(usize::MAX);
    let layers = d.grass.map_or_default(|g| g.terrain_layers(id));
    let clipped = if d.stroke.length[1] < 0.35 { 1. } else { 0. };
    if d.stroke.density > 0 && layers.is_empty() {
        material = if d.grass.is_some_and(|g| g.is_litter(id)) {
            -1.
        } else {
            clipped
        };
        projected = canopy(
            d.stroke,
            d.grass.map_or_default(|g| g.canopy_layers(id)),
            None,
        );
    } else if d.stroke.density > 0 {
        flags |= 2;
        material = f32::from_bits(index(layers.len()));
        // Custom swatches precede the layers in reverse order. Their offsets
        // are relative to the first layer, including in a relocated tree.
        let mut swatches = 0u8;
        for layer in layers.iter().rev() {
            if let Ground::Custom(m) = layer.ground {
                let [r, g, b] = m.low.map(linear_channel);
                let [x, y, z] = m.high.map(linear_channel);
                nodes.push(BoneDualQuat {
                    real: [r, g, b, m.scale],
                    dual: [x, y, z, 0.],
                });
                swatches += 1;
            }
        }
        flags |= swatches << 2;
        let mut offset = 0u8;
        for (n, layer) in layers.iter().enumerate() {
            let kind: f32 = match layer.ground {
                Ground::Grass => f32::from(layer.has_short_grass(d.stroke)),
                Ground::Litter => -1.,
                Ground::Dirt => -2.,
                Ground::Custom(_) => {
                    offset += 1;
                    -2. - f32::from(offset)
                }
            };
            let crowns = d
                .grass
                .map_or_default(|g| g.terrain_canopy_layers(id, n));
            let [lawn, shrubs, trees] = canopy(d.stroke, crowns, Some(layer.grass_density()));
            nodes.push(BoneDualQuat {
                real: [layer.clump[0], layer.clump[1], layer.weight, kind],
                dual: [
                    f32::from_bits(layer.seed),
                    f32::from_bits(u32::from_le_bytes([0, lawn, shrubs, trees])),
                    layer.variance,
                    layer.region,
                ],
            });
        }
        nodes.extend(layers.iter().map(|layer| edge_row(layer, layers.len())));
    }
    let [lawn, shrubs, trees] = projected;
    let flags = u32::from_le_bytes([flags, lawn, shrubs, trees]);
    (material, flags)
}

// Binding 8 has a pair of vec4s per record. The first holds bounds or one
// brush. The second stores the index after this subtree and its latest
// stroke, as raw u32 bits. The shader can skip a whole region without a stack.
fn write_tree(discs: &mut [Disc<'_>], nodes: &mut Vec<BoneDualQuat>) -> [f32; 4] {
    let mut extent = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    let mut latest = 0;
    for disc in discs.iter() {
        latest = latest.max(disc.rank);
        let s = disc.stroke;
        for axis in 0..2 {
            extent[axis] = extent[axis].min(s.center[axis] - s.radius);
            extent[axis + 2] = extent[axis + 2].max(s.center[axis] + s.radius);
        }
    }
    let start = nodes.len();
    nodes.push(BoneDualQuat::IDENTITY);
    let real = if discs.len() == 1 {
        let s = discs[0].stroke;
        let area = s.width * f32::midpoint(s.length[0], s.length[1]);
        let density = f32_from_f64(f64::from(s.density));
        let cover = 1.0 - (-2.0 * density * area).exp();
        [s.center[0], s.center[1], s.radius * s.radius, cover]
    } else {
        let axis = usize::from(extent[3] - extent[1] > extent[2] - extent[0]);
        let mid = discs.len() / 2;
        discs.select_nth_unstable_by(mid, |a, b| {
            a.stroke.center[axis]
                .total_cmp(&b.stroke.center[axis])
                .then(a.rank.cmp(&b.rank))
        });
        let (left, right) = discs.split_at_mut(mid);
        // Visit the newest disc's side first. Once a point matches, older
        // subtrees can no longer affect it, including an erased point.
        let (first, second) = if left.iter().any(|d| d.rank == latest) {
            (left, right)
        } else {
            (right, left)
        };
        let a = write_tree(first, nodes);
        let b = write_tree(second, nodes);
        extent = [
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[2].max(b[2]),
            a[3].max(b[3]),
        ];
        extent
    };
    // Polygon leaves carry their edges inline. The same skip link jumps over
    // either all children of a branch or all edges of a polygon.
    let polygon = match discs {
        [d] => d.polygon,
        _ => None,
    };
    if let Some(points) = polygon {
        extent = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        for (a, b) in points.iter().zip(points.iter().cycle().skip(1)) {
            for axis in 0..2 {
                extent[axis] = extent[axis].min(a[axis]);
                extent[axis + 2] = extent[axis + 2].max(a[axis]);
            }
            nodes.push(BoneDualQuat {
                real: [a[0], a[1], b[0], b[1]],
                dual: [0.; 4],
            });
        }
        let edges = &mut nodes[start + 1..];
        material_cache::index_edges(edges);
        // The strip table uses the first record plus eight per 32
        // edges for polygons of 16 or more points. The last is free.
        edges[points.len() - 1].dual = extent;
    }
    let (material, flags) = match discs {
        [d] => write_ground(d, nodes),
        _ => (0., 0),
    };
    nodes[start] = BoneDualQuat {
        real,
        dual: [
            f32::from_bits(index(nodes.len())),
            f32::from_bits(latest),
            material,
            f32::from_bits(flags),
        ],
    };
    extent
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::budget::FrameMemory;
    use crate::pack::pack_frame;
    use crate::world::{identity_pose, DrawKind, Object, Surface};
    use crate::{TerrainPatch, TerrainSample, TerrainVertex};
    use genos_scene::{Floor, Scene, Vec3};

    #[test]
    fn authored_plants_never_paint_the_terrain() -> Result<(), String> {
        let history = genos_json::parse(
            r#"{
            "terrains":{"beds":{"ground":"dirt","mix":[{"mesh":"fern","weight":1}]}},
            "templates":{"Bank":[{"terrain":"beds","weight":1,"clump":[3,8]}]},
            "strokes":[{"template":"Bank","polygon":[[-8,-8],[8,-8],[8,8],[-8,8]],
                "density":100,"length":[1,1],"width":0.01,"seed":124,
                "plants":[[1,2,3,0.5,0.2,0.25]]}]
        }"#,
        )?;
        let grass = Grass::terrain_from_json(&history, Vec3::ZERO, |_, _| Some(0.))?;
        assert!(GrassCover::new(grass.strokes(), Some(&grass))
            .nodes
            .is_empty());
        Ok(())
    }

    #[test]
    fn far_cover_tracks_lawn_density_and_woody_palette() -> Result<(), String> {
        let brush = Stroke {
            center: [0.; 2],
            radius: 5.,
            density: 110,
            length: [0.08, 0.14],
            width: 0.003,
            seed: 3,
        };
        let bytes = |g: &Grass| {
            let cover = GrassCover::new(g.strokes(), Some(g));
            cover.nodes[0].dual[3].to_bits().to_le_bytes()
        };
        let mut grass = Grass::terrain(Vec3::ZERO);
        grass.set_tree_meshes(vec!["tree".into()]);
        grass.apply(brush, |_, _| None)?;
        let [polygon, lawn, shrubs, trees] = bytes(&grass);
        assert_eq!([polygon, shrubs, trees], [0; 3]);
        assert!(lawn > 200, "full turf must survive beyond the last tuft");
        let mut plant = |density, weight, scale| -> Result<_, String> {
            grass.apply_zone(
                Stroke { density, ..brush },
                vec![("tree".into(), weight), ("fern".into(), 2)],
                true,
                vec![[scale; 2], [8.; 2]],
                vec![],
                |_, _| None,
            )?;
            Ok(bytes(&grass))
        };
        let [polygon, lawn, shrubs, trees] = plant(110, 1, 70.)?;
        assert_eq!([polygon, lawn], [0, 0]);
        assert!(shrubs > 0 && trees > 0);
        assert!(plant(110, 1, 90.)?[3] > trees);
        assert!(plant(55, 1, 70.)?[3] < trees);
        let [_, _, fewer, more] = plant(110, 4, 70.)?;
        assert!(fewer < shrubs && more > trees);
        Ok(())
    }

    #[test]
    fn litter_overrides_turf_and_erasing_clears_both() -> Result<(), String> {
        let mut world = World::from_scene(Scene::empty(Floor {
            position: Vec3::ZERO,
            half_x: 10.,
            half_z: 10.,
            color: [0.; 3],
        }));
        let brush = Stroke {
            center: [0.; 2],
            radius: 1.,
            density: 110,
            length: [0.1, 0.2],
            width: 0.02,
            seed: 3,
        };
        let mut grass = Grass::terrain(Vec3::ZERO);
        for (litter, density, expected) in [(false, 110, 1.), (true, 110, -1.), (true, 0, 0.)] {
            grass.apply_ground(Stroke { density, ..brush }, vec![], litter, |_, _| Some(0.))?;
            world.set_painted_cover(&grass);
            if density == 0 {
                assert!(world.grass_cover.nodes.is_empty());
            } else {
                assert_eq!(world.grass_cover.nodes.len(), 1);
                assert_eq!(world.grass_cover.nodes[0].dual[2], expected);
            }
        }
        Ok(())
    }

    #[test]
    fn narrow_paint_uploads_at_the_edges_but_skips_unpainted_patches() -> Result<(), String> {
        let history = genos_json::parse(
            r#"{
            "terrains":{"soil":{"ground":"dirt","mix":[{"mesh":"fern","weight":1}]}},
            "templates":{"Bank":[{"terrain":"soil","weight":1,"clump":[3,8]}]},
            "strokes":[
                {"template":"Bank","polygon":[[-200,-3],[200,-3],[200,3],[-200,3]],"density":100,"length":[1,1],"width":0.01,"seed":123},
                {"center":[0,8],"radius":1,"density":100,"length":[1,1],"width":0.01,"seed":124}
            ]}"#,
        )?;
        let field = Grass::terrain_from_json(&history, Vec3::ZERO, |_, _| None)?;
        let cover = GrassCover::new(field.strokes(), Some(&field));
        let painted = |x, z| {
            cover
                .for_patch(&Bounds {
                    center: [x, 0., z],
                    half: [0.5; 3],
                })
                .is_some()
        };
        assert!(painted(-200., -3.));
        assert!(painted(200., 3.));
        assert!(painted(0., 9.));
        assert!(!painted(0., 11.));
        Ok(())
    }

    #[test]
    fn neighbouring_tiles_share_paint_and_only_visible_terrain_uploads_it() {
        let mut world = World::from_scene(Scene::empty(Floor {
            position: Vec3::ZERO,
            half_x: 100.0,
            half_z: 100.0,
            color: [0.0; 3],
        }));
        let surface = world.surfaces.len();
        world.surfaces.push(Surface::default());
        let sample = TerrainSample {
            height: 0.0,
            normal: [0., 1., 0.],
            color: [1.; 3],
        };
        let eye = [0.0; 3];
        let mut memory = FrameMemory::default();
        let mut upload = |world: &World| {
            let pack = pack_frame(world, &identity_pose(), eye, &mut memory);
            assert!(
                pack.draw_skin.iter().all(|&(_, count)| count == 0),
                "terrain must never use skinning"
            );
            pack.bones.len()
        };
        let brush = Stroke {
            center: [0., 0.5],
            radius: 0.4,
            density: 180,
            length: [0.14, 0.5],
            width: 0.028,
            seed: 1,
        };
        world.set_grass_cover(&[brush; 128]);
        assert_eq!(upload(&world), 0);
        for x in [-0.25, 0.25] {
            let vertices = [[x - 0.25, 0.25], [x, 0.75], [x + 0.25, 0.25]]
                .map(|point| TerrainVertex::new(point, sample, sample));
            world.objects.push(Object {
                hidden: false,
                affects_light: false,
                bounds: Bounds {
                    center: [x, 0., 0.5],
                    half: [0.25, 0.1, 0.25],
                },
                kind: DrawKind::Terrain {
                    patch: TerrainPatch::new(vertices.to_vec()),
                    surface,
                    blend: 0.5,
                },
            });
            assert_eq!(upload(&world), 1);
        }
        world.set_grass_cover(&[Stroke {
            center: [8000.; 2],
            ..brush
        }]);
        assert_eq!(upload(&world), 0);
        world.set_grass_cover(&[
            brush,
            Stroke {
                density: 0,
                ..brush
            },
        ]);
        assert_eq!(upload(&world), 0);
    }
}

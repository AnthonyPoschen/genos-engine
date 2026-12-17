use super::{linear, normal, triangles, Bounds, DrawKind, Grid, Object, CELL_M, SIDE};
use genos_render::{TerrainPatch, TerrainSample, TerrainVertex};

type Sides<'a> = [Option<&'a Grid>; 4];

fn sample(grid: &Grid, sides: Sides<'_>, spacing: f32, x: u16, z: u16) -> TerrainSample {
    TerrainSample {
        height: grid.height(x, z),
        normal: normal(grid, sides, x, z, spacing),
        color: grid
            .tile
            .albedo(x, z)
            .map_or([0.4; 3], |rgb| rgb.map(linear)),
    }
}

fn interpolate(
    [x, z]: [u16; 2],
    step: u16,
    mut at: impl FnMut(u16, u16) -> TerrainSample,
) -> TerrainSample {
    let size = f32::from(step);
    let left = x.min(CELL_M - 1) / step * step;
    let top = z.min(CELL_M - 1) / step * step;
    let u = f32::from(x - left) / size;
    let v = f32::from(z - top) / size;
    let (corner, east, south) = if u + v <= 1.0 {
        (at(left, top), u, v)
    } else {
        (at(left + step, top + step), 1.0 - v, 1.0 - u)
    };
    let ne = at(left + step, top);
    let sw = at(left, top + step);
    let mix = |a: f32, b: f32, c: f32| a + east * (b - a) + south * (c - a);
    TerrainSample {
        height: mix(corner.height, ne.height, sw.height),
        normal: [0, 1, 2].map(|i| mix(corner.normal[i], ne.normal[i], sw.normal[i])),
        color: [0, 1, 2].map(|i| mix(corner.color[i], ne.color[i], sw.color[i])),
    }
}

// On the perimeter the next mesh is a triangle fan. Its centre is a
// retained sample. The smaller fans' centres lie halfway to its corners.
fn coarser(
    [x, z]: [u16; 2],
    step: u16,
    mut at: impl FnMut(u16, u16) -> TerrainSample,
) -> TerrainSample {
    let size = 2 * step;
    let edge = x.min(z).min(CELL_M - x).min(CELL_M - z);
    if edge == step && x % size == step && z % size == step {
        return at(x, z);
    }
    if 2 * edge == step {
        let [cx, cz] = [x, z].map(|n| n / size * size + step);
        let centre = at(cx, cz);
        let corner = at(2 * x - cx, 2 * z - cz);
        return TerrainSample {
            height: f32::midpoint(centre.height, corner.height),
            normal: [0, 1, 2].map(|i| f32::midpoint(centre.normal[i], corner.normal[i])),
            color: [0, 1, 2].map(|i| f32::midpoint(centre.color[i], corner.color[i])),
        };
    }
    interpolate([x, z], size, at)
}

pub(super) fn build(
    tile: &Grid,
    sides: Sides<'_>,
    parent_sides: Sides<'_>,
    [ox, oy, oz]: [f32; 3],
    spacing: f32,
    surface: usize,
    step: u16,
) -> Vec<Object> {
    let Some(border) = &tile.border else {
        unreachable!("inset grids have a parent");
    };
    let last = 2 * step == border.factor;
    let parent = |x, z| {
        interpolate([x, z], border.factor, |a, b| {
            let [u, v] = border.parent_node(a, b);
            sample(
                &border.parent,
                parent_sides,
                spacing * f32::from(border.factor),
                u,
                v,
            )
        })
    };
    let row = usize::from(CELL_M) + 1;
    let mut samples = vec![None; row * row];
    let mut fine = |x, z| {
        *samples[usize::from(z) * row + usize::from(x)].get_or_insert_with(|| {
            let mut point = sample(tile, sides, spacing, x, z);
            let edge = border.edge_distance(x, z);
            if edge < border.factor {
                let base = parent(x, z);
                let a = f32::from(edge) / f32::from(border.factor);
                let weight = a * a * (3.0 - 2.0 * a);
                for i in 0..3 {
                    point.color[i] = base.color[i] + weight * (point.color[i] - base.color[i]);
                    point.normal[i] = base.normal[i] + weight * (point.normal[i] - base.normal[i]);
                }
            }
            point
        })
    };
    let side = if step == 1 { SIDE } else { 1 };
    let width = CELL_M / side;
    let pitch = usize::from(width + 1);
    let world_x = |x| (ox + f32::from(x)) * spacing;
    let world_z = |z| (oz + f32::from(z)) * spacing;
    let mut draws = Vec::with_capacity(usize::from(side * side));
    for row in 0..side {
        for col in 0..side {
            let mut low = f32::INFINITY;
            let mut high = f32::NEG_INFINITY;
            let mut cache = vec![None; pitch * pitch];
            // Each outer quad has two extra triangles plus one per split edge interval.
            let quads = usize::from(width / step);
            let extra = if step > 1 {
                2 * (4 * quads - 4) + 4 * (usize::from(width) - quads)
            } else {
                0
            };
            let mut vertices = Vec::with_capacity(3 * (2 * quads * quads + extra));
            let (x, z) = (col * width, row * width);
            let stride = [
                border.edge_distance(x, z + width / 2),
                border.edge_distance(x + width / 2, z + width),
                border.edge_distance(x + width, z + width / 2),
                border.edge_distance(x + width / 2, z),
            ]
            .map(|distance| {
                if distance == 0 {
                    usize::from(border.factor)
                } else {
                    1
                }
            });
            triangles(pitch, usize::from(step), stride, |tri| {
                for index in tri {
                    let vertex = cache[index].get_or_insert_with(|| {
                        let x = col * width + u16::try_from(index % pitch).unwrap_or_default();
                        let z = row * width + u16::try_from(index / pitch).unwrap_or_default();
                        let mut point = fine(x, z);
                        let mut target = if last {
                            parent(x, z)
                        } else if x == 0 || x == CELL_M || z == 0 || z == CELL_M {
                            point
                        } else {
                            coarser([x, z], step, &mut fine)
                        };
                        point.height += oy;
                        target.height += oy;
                        low = low.min(point.height).min(target.height);
                        high = high.max(point.height).max(target.height);
                        TerrainVertex::new([world_x(x), world_z(z)], point, target)
                    });
                    vertices.push(*vertex);
                }
            });
            let r = f32::from(width) * spacing * 0.5;
            draws.push(Object {
                hidden: false,
                affects_light: false,
                bounds: Bounds {
                    center: [
                        world_x(col * width) + r,
                        f32::midpoint(low, high),
                        world_z(row * width) + r,
                    ],
                    half: [r, (high - low) * 0.5, r],
                },
                kind: DrawKind::Terrain {
                    patch: TerrainPatch::new(vertices),
                    surface,
                    blend: 0.0,
                },
            });
        }
    }
    draws
}

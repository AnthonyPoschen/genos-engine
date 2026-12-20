mod parts;
use super::Piece;
use genos_fracture::{box_cell, voronoi};
use genos_load::{transform_point, GltfMesh, GltfScene, MeshInstance, Primitive};
use genos_math::{Mat4, Vec2, Vec3};
use std::collections::BTreeMap;

const CELL_SPAN: f32 = 0.64;
const WELD: f32 = 0.004;

/// Append closed chunks for upright box walls. The first primitive of each
/// chunk is masonry. Any following primitives carry fittings cut to match.
///
/// # Errors
///
/// Returns a named panel error if its fracture pattern cannot be constructed.
pub fn prepare_model(model: &mut GltfScene) -> Result<(), String> {
    let prepared = super::fracture::source_names(model);
    let mut additions = Vec::new();
    let mut counts = BTreeMap::new();
    for instance in &model.instances {
        let Some(name) = instance.node_name.as_deref() else {
            continue;
        };
        if name.starts_with("loose.") && !name.contains('~') {
            let mesh = model
                .meshes
                .get(instance.mesh)
                .ok_or("loose item has no mesh")?;
            for (i, part) in parts::boxes(mesh, &instance.transform).enumerate() {
                additions.push((format!("{name}~{i}"), vec![part]));
            }
            continue;
        }
        let Some(piece) = Piece::from_node(name) else {
            continue;
        };
        if piece.role == "glass" || instance.skin.is_some() || prepared.contains(name) {
            continue;
        }
        let mesh = model
            .meshes
            .get(instance.mesh)
            .ok_or_else(|| format!("{name} has no mesh"))?;
        if matches!(piece.role.as_str(), "timber" | "door") {
            for (i, part) in parts::boxes(mesh, &instance.transform).enumerate() {
                let id = format!(
                    "damage.{}.{}~{i}.{}.shard",
                    piece.structure, piece.piece, piece.role
                );
                additions.push((id, vec![part]));
            }
            continue;
        }
        let parts: Vec<_> = mesh
            .primitives
            .iter()
            .flat_map(|primitive| {
                primitive
                    .indices
                    .as_chunks::<36>()
                    .0
                    .iter()
                    .filter_map(|indices| Block::read(primitive, indices, &instance.transform))
            })
            .collect();
        let count = counts.entry(name).or_insert(0_usize);
        for block in &parts {
            let slab = piece.role == "shell";
            let Some(panel) = Panel::from_block(block, slab) else {
                continue;
            };
            let layers: Vec<_> = parts
                .iter()
                .filter_map(|part| panel.fitting(part))
                .collect();
            let seed = format!("{name}.{count}");
            for outline in pattern(panel.size, &seed, if slab { 1.5 } else { CELL_SPAN })? {
                let mut primitives = vec![panel.extrude(block, &outline, 0., panel.size.z)];
                for (part, low, high) in &layers {
                    let cut = clip(&outline, *low, *high);
                    if cut.len() >= 3 {
                        primitives.push(panel.extrude(part, &cut, low.z, high.z));
                    }
                }
                let id = format!(
                    "damage.{}.{}~{}.{}.shard",
                    piece.structure, piece.piece, count, piece.role
                );
                additions.push((id, primitives));
                *count += 1;
            }
        }
    }
    for (name, primitives) in additions {
        model.instances.push(MeshInstance {
            mesh: model.meshes.len(),
            node_name: Some(name),
            transform: Mat4::IDENTITY.cols,
            skin: None,
        });
        model.meshes.push(GltfMesh {
            name: None,
            primitives,
        });
    }
    Ok(())
}

fn pattern(size: Vec3, seed: &str, span_m: f32) -> Result<Vec<Vec<Vec2>>, String> {
    let divisions = |span| {
        (1_u16..32)
            .find(|&n| (f32::from(n) + 0.5) * span_m >= span)
            .unwrap_or(32)
    };
    let (cols, rows) = (divisions(size.x), divisions(size.y));
    let mut state = seed.bytes().fold(2_166_136_261_u32, |hash, byte| {
        (hash ^ u32::from(byte)).wrapping_mul(16_777_619)
    });
    let mut jitter = || {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        0.17 + 0.66 * f32::from(state.to_le_bytes()[3]) / 255.
    };
    let mut seeds = Vec::new();
    for row in 0..rows {
        for col in 0..cols {
            seeds.push(Vec3::new(
                (f32::from(col) + jitter()) * size.x / f32::from(cols),
                (f32::from(row) + jitter()) * size.y / f32::from(rows),
                0.5,
            ));
        }
    }
    let hull = box_cell(Vec3::ZERO, Vec3::new(size.x, size.y, 1.));
    let cells = voronoi(&hull, &seeds).map_err(|e| format!("{seed} fracture failed {e:?}"))?;
    let mut shared: Vec<Vec2> = Vec::new();
    let mut polygons = Vec::new();
    for cell in cells {
        let face = cell
            .faces
            .iter()
            .find(|face| face.iter().all(|&i| cell.vertices[usize::from(i)].z > 0.5))
            .ok_or_else(|| format!("{seed} missing cell face"))?;
        let mut polygon = Vec::new();
        for &index in face {
            let p = cell.vertices[usize::from(index)];
            let point = Vec2::new(p.x, p.y);
            let corner = shared
                .iter()
                .copied()
                .find(|&q| (q - point).length_squared() < WELD * WELD)
                .unwrap_or_else(|| {
                    shared.push(point);
                    point
                });
            if !polygon.contains(&corner) {
                polygon.push(corner);
            }
        }
        if polygon.len() < 3 {
            return Err(format!("{seed} collapsed cell face"));
        }
        polygons.push(polygon);
    }
    Ok(polygons)
}

struct Block {
    material: Option<usize>,
    corners: [Vec3; 8],
    texture: Vec<Projection>,
}

impl Block {
    fn read(source: &Primitive, indices: &[u32], transform: &[f32; 16]) -> Option<Self> {
        let mut corners = Vec::new();
        let mut texture = Vec::new();
        for triangle in indices.as_chunks::<3>().0 {
            let vertex = |i: u32| {
                let index = usize::try_from(i).ok()?;
                let [x, y, z] = transform_point(transform, *source.positions.get(index)?);
                Some((Vec3::new(x, y, z), source.texcoords.get(index)))
            };
            let (a, uv_a) = vertex(triangle[0])?;
            let (b, uv_b) = vertex(triangle[1])?;
            let (c, uv_c) = vertex(triangle[2])?;
            for v in [a, b, c] {
                if !corners.contains(&v) {
                    corners.push(v);
                }
            }
            if let (Some(&[u, v]), Some(&[s, t]), Some(&[i, j])) = (uv_a, uv_b, uv_c) {
                let cross = (b - a).cross(c - a);
                let reciprocal = cross / cross.length_squared();
                texture.push(Projection {
                    origin: a,
                    normal: cross.normalize(),
                    uv: Vec2::new(u, v),
                    du: Vec2::new(s - u, t - v),
                    dv: Vec2::new(i - u, j - v),
                    u_axis: (c - a).cross(reciprocal),
                    v_axis: reciprocal.cross(b - a),
                });
            }
        }
        Some(Self {
            material: source.material,
            corners: corners.try_into().ok()?,
            texture,
        })
    }
}

struct Projection {
    origin: Vec3,
    normal: Vec3,
    uv: Vec2,
    du: Vec2,
    dv: Vec2,
    u_axis: Vec3,
    v_axis: Vec3,
}

impl Projection {
    fn map(&self, p: Vec3) -> [f32; 2] {
        let delta = p - self.origin;
        let uv = self.uv + self.du * delta.dot(self.u_axis) + self.dv * delta.dot(self.v_axis);
        [uv.x, uv.y]
    }
}

struct Panel {
    origin: Vec3,
    along: Vec3,
    across: Vec3,
    size: Vec3,
}

impl Panel {
    fn from_block(block: &Block, slab: bool) -> Option<Self> {
        let mut points = block.corners;
        points.sort_by(|a, b| a.y.total_cmp(&b.y));
        let height = points[7].y - points[0].y;
        if (!slab && height < 1.)
            || points[3].y - points[0].y > WELD
            || points[7].y - points[4].y > WELD
        {
            return None;
        }
        let mut origin = points[0];
        points[1..4].sort_by(|a, b| {
            (*a - origin)
                .length_squared()
                .total_cmp(&(*b - origin).length_squared())
        });
        let mut along = points[2] - origin;
        let across = points[1] - origin;
        if slab {
            if across.length() < 1. || along.length() < 1. || height < 0.05 {
                return None;
            }
            let along = along.normalize();
            let length = (points[2] - origin).length();
            let parallel = Vec3::Y.cross(along);
            let width = across.dot(parallel);
            if width < 0. {
                origin += across;
            }
            return Some(Self {
                origin,
                along,
                across: Vec3::Y,
                size: Vec3::new(length, width.abs(), height),
            });
        }
        if across.length() < 0.2 || along.normalize().dot(across.normalize()).abs() > 0.02 {
            return None;
        }
        if along.cross(Vec3::Y).dot(across) < 0. {
            origin += along;
            along = -along;
        }
        let panel = Self {
            origin,
            along: along.normalize(),
            across: along.normalize().cross(Vec3::Y),
            size: Vec3::new(along.length(), height, across.length()),
        };
        for point in points {
            let p = panel.project(point);
            if [
                p.x.abs().min((p.x - panel.size.x).abs()),
                p.z.abs().min((p.z - panel.size.z).abs()),
            ]
            .iter()
            .any(|&d| d > WELD * 2.)
            {
                return None;
            }
        }
        Some(panel)
    }

    fn project(&self, point: Vec3) -> Vec3 {
        let d = point - self.origin;
        Vec3::new(
            d.dot(self.along),
            d.dot(self.across.cross(self.along)),
            d.dot(self.across),
        )
    }

    fn fitting<'a>(&self, part: &'a Block) -> Option<(&'a Block, Vec3, Vec3)> {
        let mut low = self.project(part.corners[0]);
        let mut high = low;
        for p in part.corners.map(|v| self.project(v)) {
            low = Vec3::new(low.x.min(p.x), low.y.min(p.y), low.z.min(p.z));
            high = Vec3::new(high.x.max(p.x), high.y.max(p.y), high.z.max(p.z));
        }
        if high.z > self.size.z + 0.45
            || low.z < -0.3
            || high.x <= 0.
            || low.x >= self.size.x
            || (self.across.y > 0.5 && low.z < self.size.z - WELD)
            || (self.across.y < 0.5 && high.y - low.y >= 1. && high.z - low.z >= 0.2)
        {
            return None;
        }
        Some((part, low, high))
    }

    fn extrude(&self, block: &Block, outline: &[Vec2], back: f32, front: f32) -> Primitive {
        let mut out = Primitive {
            material: block.material,
            ..Primitive::default()
        };
        let ring = |z| {
            outline
                .iter()
                .map(|p| {
                    self.origin
                        + (self.along * p.x + self.across.cross(self.along) * p.y + self.across * z)
                })
                .collect::<Vec<_>>()
        };
        let mut a = ring(back);
        let b = ring(front);
        face(&mut out, block, &b);
        for i in 0..a.len() {
            let next = (i + 1) % a.len();
            face(&mut out, block, &[a[i], a[next], b[next], b[i]]);
        }
        a.reverse();
        face(&mut out, block, &a);
        if !out.texcoords.is_empty() {
            out.texcoord_sets.push(out.texcoords.clone());
        }
        out
    }
}

fn face(out: &mut Primitive, block: &Block, points: &[Vec3]) {
    let normal = points[1..]
        .windows(2)
        .map(|edge| (edge[0] - points[0]).cross(edge[1] - points[0]))
        .fold(Vec3::ZERO, |sum, n| sum + n)
        .normalize();
    let anchor = fan_origin(points, normal);
    let texture = block
        .texture
        .iter()
        .max_by(|a, b| a.normal.dot(normal).total_cmp(&b.normal.dot(normal)));
    let base = u32::try_from(out.positions.len()).unwrap_or_default();
    for index in 0..points.len() {
        let p = points[(index + anchor) % points.len()];
        out.positions.push([p.x, p.y, p.z]);
        out.normals.push([normal.x, normal.y, normal.z]);
        if let Some(t) = texture {
            out.texcoords.push(t.map(p));
        }
        if index >= 2 {
            let end = base + u32::try_from(index).unwrap_or_default();
            out.indices.extend([base, end - 1, end]);
        }
    }
}

fn fan_origin(points: &[Vec3], normal: Vec3) -> usize {
    let n = points.len();
    let mut best = (0, f32::NEG_INFINITY);
    for (start, &p) in points.iter().enumerate() {
        let mut smallest = f32::INFINITY;
        for j in 1..n - 1 {
            let a = points[(start + j) % n] - p;
            let b = points[(start + j + 1) % n] - p;
            let area = a.cross(b).dot(normal);
            smallest = smallest.min(area);
        }
        if smallest > best.1 {
            best = (start, smallest);
        }
    }
    best.0
}

fn clip(outline: &[Vec2], low: Vec3, high: Vec3) -> Vec<Vec2> {
    let mut polygon = outline.to_vec();
    for (axis, bound) in [
        (Vec2::new(-1., 0.), -low.x),
        (Vec2::new(1., 0.), high.x),
        (Vec2::new(0., -1.), -low.y),
        (Vec2::new(0., 1.), high.y),
    ] {
        let Some(mut a) = polygon.last().copied() else {
            break;
        };
        let mut next = Vec::new();
        for b in polygon {
            let da = a.dot(axis) - bound;
            let db = b.dot(axis) - bound;
            if (da > 0.) != (db > 0.) {
                next.push(a.lerp(b, da / (da - db)));
            }
            if db <= 0. {
                next.push(b);
            }
            a = b;
        }
        polygon = next;
    }
    let mut cut = Vec::new();
    for p in polygon {
        if cut
            .iter()
            .all(|&v: &Vec2| (v - p).length_squared() >= WELD * WELD)
        {
            cut.push(p);
        }
    }
    while cut.len() >= 3 {
        let len = cut.len();
        let Some(i) = (0..len).find(|&i| {
            let a = cut[(i + len - 1) % len];
            let b = cut[i];
            let edge = cut[(i + 1) % len] - a;
            (b - a).dot(Vec2::new(-edge.y, edge.x)).abs() < WELD * edge.length()
        }) else {
            break;
        };
        cut.remove(i);
    }
    cut
}

#[cfg(test)]
mod tests;

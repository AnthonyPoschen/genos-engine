use super::{
    atlas,
    body::Body,
    math::{add, cross, dot, index, len, mix, mul, number, sub, unit, Plane, Point},
    motion::{self, Clip, Track},
    rig::Rig,
    Result,
};
use num_traits::ToPrimitive;
use serde_json::{json, Value};
use std::{collections::HashMap, fs, path::Path};
#[derive(Default)]
struct Binary {
    bytes: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
}
fn pad(bytes: &mut Vec<u8>, value: u8) {
    bytes.resize(bytes.len().next_multiple_of(4), value);
}
fn float(x: f64) -> f32 {
    x.to_f32().unwrap_or_default()
}
impl Binary {
    fn view(&mut self, data: &[u8]) -> usize {
        pad(&mut self.bytes, 0);
        self.views
            .push(json!({"buffer":0,"byteOffset":self.bytes.len(),"byteLength":data.len()}));
        self.bytes.extend(data);
        self.views.len() - 1
    }
    fn accessor(&mut self, data: &[u8], kind: &str, component: u32, count: usize) -> usize {
        let view = self.view(data);
        self.accessors
            .push(json!({"bufferView":view,"componentType":component,"type":kind,"count":count}));
        self.accessors.len() - 1
    }
    fn floats<const N: usize>(&mut self, points: &[[f64; N]]) -> usize {
        let kind = match N {
            1 => "SCALAR",
            2 => "VEC2",
            3 => "VEC3",
            4 => "VEC4",
            _ => "MAT4",
        };
        let bytes: Vec<_> = points
            .iter()
            .flatten()
            .flat_map(|&x| float(x).to_le_bytes())
            .collect();
        let id = self.accessor(&bytes, kind, 5126, points.len());
        if N == 3 || N == 1 {
            let mut min = [f32::INFINITY; N];
            let mut max = [f32::NEG_INFINITY; N];
            for p in points {
                for i in 0..N {
                    min[i] = min[i].min(float(p[i]));
                    max[i] = max[i].max(float(p[i]));
                }
            }
            self.accessors[id]["min"] = json!(&min[..]);
            self.accessors[id]["max"] = json!(&max[..]);
        }
        id
    }
    fn write(self, mut tree: Value, path: &Path) -> Result<()> {
        let mut bin = self.bytes;
        tree["accessors"] = Value::Array(self.accessors);
        tree["bufferViews"] = Value::Array(self.views);
        tree["buffers"] = json!([{"byteLength":bin.len()}]);
        let mut data = serde_json::to_vec(&tree)?;
        pad(&mut data, b' ');
        pad(&mut bin, 0);
        let total = 28 + data.len() + bin.len();
        let mut glb = b"glTF\x02\0\0\0".to_vec();
        glb.extend(u32::try_from(total)?.to_le_bytes());
        for (tag, bytes) in [(b"JSON", data), (b"BIN\0", bin)] {
            glb.extend(u32::try_from(bytes.len())?.to_le_bytes());
            glb.extend(tag);
            glb.extend(bytes);
        }
        fs::write(path, glb)?;
        Ok(())
    }
}
struct Skin<'a> {
    nodes: HashMap<&'a str, usize>,
    rest: HashMap<&'a str, Point>,
}
impl<'a> Skin<'a> {
    fn build(rig: &'a Rig, tree: &mut Value, bin: &mut Binary) -> Result<Self> {
        let nodes: HashMap<_, _> = rig
            .bones
            .iter()
            .enumerate()
            .map(|(i, b)| (b.name.as_str(), i + 2))
            .collect();
        let mut rest = HashMap::new();
        let mut inverse = Vec::new();
        let mut hierarchy = vec![vec![]; rig.bones.len() + 2];
        for (k, bone) in rig.bones.iter().enumerate() {
            let parent = bone.parent.as_deref().map_or(0, |name| nodes[name]);
            let local = if parent == 0 {
                bone.position
            } else {
                sub(bone.position, rig.bones[parent - 2].position)
            };
            rest.insert(bone.name.as_str(), local);
            tree["nodes"]
                .as_array_mut()
                .ok_or("missing nodes")?
                .push(json!({"name":bone.name,"translation":local}));
            hierarchy[parent].push(k + 2);
            let [x, y, z] = bone.position;
            inverse.push([
                1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., -x, -y, -z, 1.,
            ]);
        }
        for (i, children) in hierarchy.into_iter().enumerate() {
            if !children.is_empty() {
                tree["nodes"][i]["children"] = json!(children);
            }
        }
        tree["nodes"][1]["skin"] = json!(0);
        let joints: Vec<_> = (2..rig.bones.len() + 2).collect();
        tree["skins"] =
            json!([{"skeleton":0,"joints":joints,"inverseBindMatrices":bin.floats(&inverse)}]);
        Ok(Self { nodes, rest })
    }
    fn attributes(
        &self,
        rig: &Rig,
        ids: &[usize],
        attrs: &mut Value,
        bin: &mut Binary,
    ) -> Result<()> {
        let mut joints = Vec::new();
        let mut weights = Vec::new();
        for &id in ids {
            let mut indices = [0_u16; 4];
            let mut row = [0.; 4];
            for (slot, (bone, w)) in rig.weights[id].iter().enumerate() {
                if slot >= 4 || !w.is_finite() || *w < 0. {
                    return Err(format!("invalid influence on vertex {}", id + 1).into());
                }
                indices[slot] = u16::try_from(self.nodes[bone.as_str()] - 2)?;
                row[slot] = *w;
            }
            let total = row.iter().sum::<f64>();
            if total <= 0. {
                return Err("unweighted vertex".into());
            }
            joints.extend(indices.into_iter().flat_map(u16::to_le_bytes));
            weights.push(row.map(|v| v / total));
        }
        attrs["JOINTS_0"] = json!(bin.accessor(&joints, "VEC4", 5123, ids.len()));
        attrs["WEIGHTS_0"] = json!(bin.floats(&weights));
        Ok(())
    }
    fn animation(&self, clip: &Clip, bin: &mut Binary) -> Value {
        let mut channels = Vec::new();
        let mut samplers = Vec::new();
        for track in &clip.tracks {
            let (times, turns, offsets) = samples(track, clip.duration);
            let time = bin.floats(&times);
            let node = self.nodes[track.bone.as_str()];
            let mut channel = |path: &str, output: usize| {
                channels.push(json!({"sampler":samplers.len(),"target":{"node":node,"path":path}}));
                samplers.push(json!({"input":time,"output":output,"interpolation":"LINEAR"}));
            };
            channel("rotation", bin.floats(&turns));
            if offsets.iter().any(|&p| len(p) > 0.) {
                let local = self.rest[track.bone.as_str()];
                let translations: Vec<_> = offsets.iter().map(|&v| add(local, v)).collect();
                channel("translation", bin.floats(&translations));
            }
        }
        json!({"name":clip.name,"channels":channels,"samplers":samplers})
    }
}

fn samples(track: &Track, duration: f64) -> (Vec<[f64; 1]>, Vec<motion::Rotation>, Vec<Point>) {
    let mut times = Vec::new();
    for keys in track.keys.windows(2) {
        let delta = sub(keys[1].rotation, keys[0].rotation);
        let count = index(delta.into_iter().map(f64::abs).fold(0., f64::max).ceil()).max(1);
        for i in 0..count {
            times.push(keys[0].time + (keys[1].time - keys[0].time) * number(i) / number(count));
        }
    }
    times.extend([0., track.keys.last().map_or(0., |k| k.time), duration]);
    let mut times: Vec<_> = times
        .into_iter()
        .map(|v| [f64::from(float(v.clamp(0., duration)))])
        .collect();
    times.sort_by(|a, b| a[0].total_cmp(&b[0]));
    times.dedup();
    let mut turns = Vec::new();
    let mut offsets = Vec::new();
    for &[time] in &times {
        let hi = track
            .keys
            .partition_point(|key| key.time < time)
            .min(track.keys.len() - 1);
        let (a, b) = (&track.keys[hi.saturating_sub(1)], &track.keys[hi]);
        let t = ((time - a.time) / (b.time - a.time).max(1e-10)).clamp(0., 1.);
        turns.push(motion::turn(mix(a.rotation, b.rotation, t)));
        offsets.push(mix(
            a.offset.unwrap_or_default(),
            b.offset.unwrap_or_default(),
            t,
        ));
    }
    (times, turns, offsets)
}

#[derive(Default)]
struct Surface {
    ids: Vec<usize>,
    positions: Vec<Point>,
    normals: Vec<Point>,
    uv: Vec<[f64; 2]>,
    indices: Vec<u32>,
}
fn surface(body: &Body, uv: &[Plane]) -> Result<Surface> {
    let shown = body.visible()?;
    let mut normals = vec![[0.; 3]; body.points.len()];
    let mut triangles = Vec::new();
    for &i in &shown {
        let tri = body.faces[i];
        let points = tri.map(|id| body.points[id]);
        let normal = unit(cross(sub(points[1], points[0]), sub(points[2], points[0])));
        triangles.push(normal);
        for j in 0..3 {
            let a = unit(sub(points[(j + 1) % 3], points[j]));
            let b = unit(sub(points[(j + 2) % 3], points[j]));
            normals[tri[j]] = add(
                normals[tri[j]],
                mul(normal, dot(a, b).clamp(-1., 1.).acos()),
            );
        }
    }
    let mut result = Surface::default();
    let mut unique = HashMap::new();
    for (i, normal) in shown.into_iter().zip(triangles) {
        for (k, &id) in body.faces[i].iter().enumerate() {
            let smooth = unit(normals[id]);
            let vertex = if dot(smooth, normal) < 55_f64.to_radians().cos() {
                normal
            } else {
                smooth
            };
            let tex = uv[i][k];
            let key = (id, vertex.map(f64::to_bits), tex.map(f64::to_bits));
            let next = u32::try_from(result.ids.len())?;
            let idx = *unique.entry(key).or_insert_with(|| {
                result.ids.push(id);
                result.positions.push(mul(body.points[id], 0.001));
                result.normals.push(vertex);
                result.uv.push(tex);
                next
            });
            result.indices.push(idx);
        }
    }
    Ok(result)
}

pub fn export(body: &Body, uv: &[Plane], clips: &[Clip], out: &Path, size: usize) -> Result<()> {
    let model = surface(body, uv)?;
    let mut bin = Binary::default();
    let mut tree = json!({"asset":{"version":"2.0","generator":"Genos Dunlin"},"scene":0,"scenes":[{"nodes":[0,1]}],"nodes":[{"name":"skeleton"},{"name":"Dunlin","mesh":0}],
 "textures":[{"source":0},{"source":1},{"source":2}],
 "materials":[{"name":"Dunlin","pbrMetallicRoughness":{"baseColorTexture":{"index":0},"metallicRoughnessTexture":{"index":1},"metallicFactor":1,"roughnessFactor":1},"occlusionTexture":{"index":1},"normalTexture":{"index":2}}]});
    let mut images = Vec::new();
    for name in ["albedo", "orm", "normal"] {
        let view = bin.view(&fs::read(out.join(format!("dunlin_{name}.png")))?);
        images.push(json!({"mimeType":"image/png","bufferView":view}));
    }
    tree["images"] = json!(images);
    let mut attrs = json!({"POSITION":bin.floats(&model.positions),"NORMAL":bin.floats(&model.normals),"TEXCOORD_0":bin.floats(&model.uv)});
    let bytes: Vec<_> = model.indices.iter().flat_map(|v| v.to_le_bytes()).collect();
    let index = bin.accessor(&bytes, "SCALAR", 5125, model.indices.len());
    if !body.rig.bones.is_empty() {
        let skin = Skin::build(&body.rig, &mut tree, &mut bin)?;
        skin.attributes(&body.rig, &model.ids, &mut attrs, &mut bin)?;
        if !clips.is_empty() {
            tree["animations"] = Value::Array(
                clips
                    .iter()
                    .map(|clip| skin.animation(clip, &mut bin))
                    .collect(),
            );
        }
    }
    tree["meshes"] =
        json!([{"primitives":[{"indices":index,"attributes":attrs,"material":0,"mode":4}]}]);
    let path = out.join("dunlin.glb");
    bin.write(tree, &path)?;
    verify(&path, &model, size)
}
fn verify(path: &Path, model: &Surface, size: usize) -> Result<()> {
    let bytes = fs::read(path)?;
    let word = |i: usize| -> Result<usize> {
        Ok(usize::try_from(u32::from_le_bytes(
            bytes[i..i + 4].try_into()?,
        ))?)
    };
    if bytes.get(..4) != Some(b"glTF") || word(8)? != bytes.len() {
        return Err("invalid glTF header".into());
    }
    let end = 20 + word(12)?;
    let tree: Value = serde_json::from_slice(&bytes[20..end])?;
    let primitive = &tree["meshes"][0]["primitives"][0];
    let accessor = |field: &Value| -> Result<(&[u8], usize)> {
        let spec = &tree["accessors"][field
            .as_u64()
            .ok_or("missing accessor")?
            .to_usize()
            .ok_or("index")?];
        let index = spec["bufferView"]
            .as_u64()
            .ok_or("missing view")?
            .to_usize()
            .ok_or("view")?;
        let offset = tree["bufferViews"][index]["byteOffset"]
            .as_u64()
            .ok_or("offset")?
            .to_usize()
            .ok_or("offset")?;
        Ok((
            &bytes[end + 8 + offset..],
            spec["count"]
                .as_u64()
                .ok_or("count")?
                .to_usize()
                .ok_or("count")?,
        ))
    };
    let (indices, count) = accessor(&primitive["indices"])?;
    if count != model.indices.len() {
        return Err("GLB face count changed".into());
    }
    let (points, n) = accessor(&primitive["attributes"]["POSITION"])?;
    if n != model.positions.len() {
        return Err("GLB vertex count changed".into());
    }
    let read = |bytes: &[u8], i: usize| -> Result<f64> {
        Ok(f64::from(f32::from_le_bytes(
            bytes[4 * i..4 * i + 4].try_into()?,
        )))
    };
    for (i, &p) in model.positions.iter().flatten().enumerate() {
        if (read(points, i)? - p).abs() > 1e-6 {
            return Err("GLB position changed".into());
        }
    }
    let (tex, _) = accessor(&primitive["attributes"]["TEXCOORD_0"])?;
    let mut triangles = Vec::new();
    for tri in indices[..4 * count].as_chunks::<12>().0 {
        let mut plane = [[0.; 2]; 3];
        for (uv, bytes) in plane.iter_mut().zip(tri.as_chunks::<4>().0) {
            let i = usize::try_from(u32::from_le_bytes(*bytes))?;
            *uv = [read(tex, 2 * i)?, read(tex, 2 * i + 1)?];
        }
        triangles.push(plane);
    }
    atlas::check(&triangles, size)?;
    Ok(())
}

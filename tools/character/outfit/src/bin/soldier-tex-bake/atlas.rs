use super::{
    layers::{Layers, Pixel, Stitch},
    Job, Run, Scene,
};
use genos_character_outfit::filters::{gaussian, linear, nearest_pixels, srgb};
use genos_character_outfit::tex::{edge, edge_faces, Raster};
use genos_character_outfit::{
    edges, json, linspace, num, percentile, HashSet, Result, Value, Vec3,
};
use num_traits::ToPrimitive;
struct Stitches {
    near: Vec<usize>,
    phase: Vec<f32>,
    island: Vec<usize>,
}
impl Stitches {
    fn new(scene: &Scene, faces: &[usize], size: usize, st: &Stitch) -> Self {
        let mut phase = vec![0.; size * size];
        let mut island = vec![0; size * size];
        let included: HashSet<_> = faces.iter().copied().collect();
        let sides = edge_faces(&scene.body);
        let mut seen = HashSet::new();
        for (_, face) in &scene.body.faces {
            for (first, second) in edges(face) {
                let key = edge(first, second);
                if !seen.insert(key) {
                    continue;
                }
                let fs = &sides[&key];
                if fs.len() != 1 && !(fs.len() == 2 && scene.groups[fs[0]] != scene.groups[fs[1]]) {
                    continue;
                }
                let start = scene.body.pos[key.0];
                let delta = scene.body.pos[key.1] - start;
                let length = delta.length();
                if length < 1e-9 {
                    continue;
                }
                let ph = start.dot(delta / length) / (st.pitch_mm / 1000.);
                let change = length / (st.pitch_mm / 1000.);
                for &k in fs {
                    if !included.contains(&k) {
                        continue;
                    }
                    let fid = scene.body.faces[k].0;
                    let start_uv = scene.uv[&(fid, key.0)] * num(size) - 0.5;
                    let end_uv = scene.uv[&(fid, key.1)] * num(size) - 0.5;
                    let count = ((end_uv - start_uv).abs().max_element() * 2.)
                        .ceil()
                        .to_usize()
                        .unwrap_or_default()
                        + 1;
                    for t in linspace(0., 1., count) {
                        let [x, y] = (start_uv + (end_uv - start_uv) * t).to_array().map(|x| {
                            x.round_ties_even()
                                .clamp(0., num(size - 1))
                                .to_usize()
                                .unwrap_or_default()
                        });
                        let index = y * size + x;
                        phase[index] = (ph + change * t).to_f32().unwrap_or_default();
                        island[index] = scene.island[k];
                    }
                }
            }
        }
        let near = nearest_pixels(
            &island.iter().map(|&first| first != 0).collect::<Vec<_>>(),
            size,
        );
        Self {
            near,
            phase,
            island,
        }
    }
}
impl Job {
    pub fn atlas(
        &self,
        scene: &Scene,
        runs: &[Run],
        layers: &Layers,
        atlas: &str,
        legend: &mut Value,
    ) -> Result {
        let size = self.size;
        let runs: Vec<_> = runs.iter().filter(|r| r.atlas == atlas).collect();
        let mut faces: Vec<_> = runs.iter().flat_map(|r| r.faces.iter().copied()).collect();
        faces.sort_unstable();
        if faces.is_empty() {
            return Err(format!("empty atlas {atlas}").into());
        }
        let raster = Raster::new(&scene.body, &faces, &scene.uv, size, Some(&scene.normals))?;
        let covered: Vec<_> = raster.owner.iter().map(|&k| k != usize::MAX).collect();
        if !covered.contains(&true) {
            return Err(format!("no texels on {atlas}").into());
        }
        let owners: Vec<_> = nearest_pixels(&covered, size)
            .into_iter()
            .map(|i| raster.owner[i])
            .collect();
        let mut maps = self.maps(scene, &runs, &owners, legend)?;
        let spacing: Vec<_> = owners.iter().map(|&i| scene.spacing[i]).collect();
        let mut height = vec![0.; maps.len()];
        let part = |k: usize| scene.owners.owners[k].as_deref().unwrap_or("");
        let facial = face_mask(scene, atlas, layers, &owners, &covered, size)?;
        let stitches = layers
            .stitch
            .atlases
            .iter()
            .any(|name| name == atlas)
            .then(|| Stitches::new(scene, &faces, size, &layers.stitch));
        let dirt = layers.ground_dirt.atlases.iter().any(|name| name == atlas);
        let mut middle = 0;
        let mut count = 0;
        for (i, &k) in owners.iter().enumerate() {
            if !covered[i] {
                continue;
            }
            count += 1;
            let map = &mut maps[i];
            let p = raster.pos[i].as_dvec3();
            if (11..245).contains(&map.orm[2]) {
                middle += 1;
            }
            let mut pixel = Pixel {
                color: linear(Vec3::from_array(map.color.map(|v| f64::from(v) / 255.))),
                height: 0.,
                rough: f64::from(map.orm[1]) / 255.,
            };
            if let Some(webbing) = &layers.webbing {
                let root = scene.root(k);
                if atlas == "kit" && matches!(root, "armour" | "belt") {
                    webbing.apply(p, root == "belt", &mut pixel);
                }
            }
            if let Some(st) = &stitches {
                let j = st.near[i];
                if j != usize::MAX && st.island[j] == scene.island[k] {
                    let separation = num((i % size).abs_diff(j % size))
                        .hypot(num((i / size).abs_diff(j / size)));
                    layers.stitch.apply(
                        separation * spacing[i] * 1000.,
                        f64::from(st.phase[j]),
                        &mut pixel,
                    );
                }
            }
            if dirt {
                layers
                    .ground_dirt
                    .apply(p, raster.normals[i].as_dvec3(), &mut pixel);
            }
            if let Some((eyes, mouth, lips)) = &facial {
                layers
                    .face
                    .apply(p, part(k), *eyes, lips[i], *mouth, &mut pixel);
                match part(k) {
                    "eyeball_l" => layers.iris.apply(p - eyes[0], &mut pixel),
                    "eyeball_r" => layers.iris.apply(p - eyes[1], &mut pixel),
                    _ => (),
                }
            }
            map.color = srgb(pixel.color);
            map.orm[1] = (pixel.rough.clamp(0., 1.) * 255.)
                .round_ties_even()
                .to_u8()
                .unwrap_or_default();
            height[i] = pixel.height;
        }
        self.write_maps(
            atlas,
            &mut maps,
            &height,
            &spacing,
            layers.normal_v_sign.unwrap_or(1.),
        )?;
        let texel = percentile(faces.iter().map(|&k| scene.spacing[k]).collect(), 0.5);
        println!(
            "{}",
            json!({atlas:{"runs":runs.iter().map(|r|&r.name).collect::<Vec<_>>(),"covered":(num(count)/num(size*size)*1000.).round_ties_even()/1000.,"metal_mid_share":(num(middle)/num(count)*1e4).round_ties_even()/1e4,"texel_mm_p50":(texel*1e5).round_ties_even()/100.}})
        );
        Ok(())
    }
}
type FaceMask = ([Vec3; 2], f64, Vec<f64>);
fn face_mask(
    scene: &Scene,
    atlas: &str,
    layers: &Layers,
    owners: &[usize],
    covered: &[bool],
    size: usize,
) -> Result<Option<FaceMask>> {
    let body = &scene.body;
    let part = |k: usize| scene.owners.owners[k].as_deref().unwrap_or("");
    let facial = if atlas == "skin"
        && ["eyeball_l", "eyeball_r", "lips"]
            .iter()
            .all(|&name| body.parts.contains_key(name))
    {
        let eyes = [
            body.mean(body.part("eyeball_l")?),
            body.mean(body.part("eyeball_r")?),
        ];
        let mouth = body.mean(body.part("lips")?).y;
        let mask = owners
            .iter()
            .enumerate()
            .map(|(i, &k)| {
                if covered[i] && part(k) == "lips" {
                    1.
                } else {
                    0.
                }
            })
            .collect();
        Some((
            eyes,
            mouth,
            gaussian(mask, size, layers.face.lips_soften_px),
        ))
    } else {
        None
    };
    Ok(facial)
}

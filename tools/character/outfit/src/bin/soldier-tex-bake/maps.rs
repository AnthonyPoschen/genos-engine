use super::{Job, Run, Scene};
use genos_character_outfit::filters::bytes;
use genos_character_outfit::{fs, read, HashSet, Result, Value, Vec3};
use num_traits::ToPrimitive;
#[derive(Default, Clone)]
pub struct Map {
    pub color: [u8; 3],
    pub normal: [u8; 3],
    pub orm: [u8; 3],
    pub tint: [u8; 4],
}
fn gradient(height: &[f64], i: usize, index: usize, stride: usize, size: usize) -> f64 {
    if index == 0 {
        height[i + stride] - height[i]
    } else if index + 1 == size {
        height[i] - height[i - stride]
    } else {
        (height[i + stride] - height[i - stride]) * 0.5
    }
}
impl Job {
    pub fn maps(
        &self,
        scene: &Scene,
        runs: &[&Run],
        owners: &[usize],
        legend: &mut Value,
    ) -> Result<Vec<Map>> {
        let mut maps = vec![Map::default(); owners.len()];
        for run in runs {
            let dir = |name: &str| self.out.join("runs").join(name).join("out");
            let load = |name: &str, kind: &str| -> Result<Vec<u8>> {
                let path = dir(name).join(format!("{name}_{kind}.png"));
                let im = genos_load::decode_image(&fs::read(&path)?)
                    .map_err(|e| format!("{}: {e:?}", path.display()))?;
                if usize::try_from(im.width)? != self.size || im.height != im.width {
                    return Err("unexpected bake size".into());
                }
                Ok(im.pixels)
            };
            let set: HashSet<_> = run.faces.iter().copied().collect();
            for kind in ["albedo", "normal", "orm", "tint_mask"] {
                let pixels = load(&run.name, kind)?;
                let bare = if run.bare && kind != "tint_mask" {
                    Some(load(&format!("{}_bare", run.name), kind)?)
                } else {
                    None
                };
                for (i, &k) in owners.iter().enumerate() {
                    if !set.contains(&k) {
                        continue;
                    }
                    let offset = i * 4;
                    if kind == "tint_mask" {
                        maps[i].tint.copy_from_slice(&pixels[offset..offset + 4]);
                        continue;
                    }
                    let mut rgb = [0; 3];
                    for (j, v) in rgb.iter_mut().enumerate() {
                        *v = if let Some(other) = &bare {
                            let share = scene.bare[k];
                            (f64::from(pixels[offset + j]) * (1. - share)
                                + f64::from(other[offset + j]) * share)
                                .round_ties_even()
                                .to_u8()
                                .unwrap_or_default()
                        } else {
                            pixels[offset + j]
                        };
                    }
                    match kind {
                        "albedo" => maps[i].color = rgb,
                        "normal" => maps[i].normal = rgb,
                        _ => maps[i].orm = rgb,
                    }
                }
            }
            legend[&run.name] = read(dir(&run.name).join(format!("{}_materials.json", run.name)))?;
        }
        Ok(maps)
    }
    pub fn write_maps(
        &self,
        atlas: &str,
        maps: &mut [Map],
        height: &[f64],
        spacing: &[f64],
        sign: f64,
    ) -> Result {
        let size = self.size;
        if height.iter().any(|&h| h != 0.) {
            for (i, map) in maps.iter_mut().enumerate() {
                let gx = gradient(height, i, i % size, 1, size);
                let gy = gradient(height, i, i / size, size, size);
                let mut normal = Vec3::from_array(map.normal.map(|v| f64::from(v) / 127.5 - 1.));
                normal.x -= gx / spacing[i];
                normal.y -= sign * gy / spacing[i];
                normal.z = normal.z.max(0.001);
                map.normal = bytes((normal.normalize() * 0.5 + 0.5) * 255.);
            }
        }
        let width = u32::try_from(size)?;
        for kind in ["albedo", "normal", "orm"] {
            let rgb: Vec<_> = maps
                .iter()
                .flat_map(|m| match kind {
                    "albedo" => m.color,
                    "normal" => m.normal,
                    _ => m.orm,
                })
                .collect();
            fs::write(
                self.out.join(format!("{atlas}_{kind}.png")),
                genos_load::encode_rgb(width, width, &rgb),
            )?;
        }
        let rgba: Vec<_> = maps.iter().flat_map(|m| m.tint).collect();
        fs::write(
            self.out.join(format!("{atlas}_tint_mask.png")),
            genos_meshkernel::raster::png_rgba(&rgba, size, size),
        )?;
        Ok(())
    }
}

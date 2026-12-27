use genos_tools::{files, Result};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    fs,
    io::BufWriter,
    path::{Path, PathBuf},
};
struct Image {
    width: u16,
    height: u16,
    data: Vec<u8>,
}
impl Image {
    fn load(path: &PathBuf) -> Result<Self> {
        let src = fs::read(path)?;
        let header = src.get(..18).ok_or("short TGA header")?;
        let width = u16::from_le_bytes([header[12], header[13]]);
        let height = u16::from_le_bytes([header[14], header[15]]);
        let channels = match (header[2], header[16]) {
            (3, 8) => 1,
            (2, 24) => 3,
            (2, 32) => 4,
            _ => return Err(format!("unsupported TGA {}", path.display()).into()),
        };
        let start = 18 + usize::from(header[0]);
        let stride = usize::from(width) * channels;
        if stride == 0 || height == 0 {
            return Err("empty TGA".into());
        }
        let bytes = src
            .get(start..start + stride * usize::from(height))
            .ok_or("truncated TGA")?;
        let mut data = Vec::with_capacity(bytes.len() / channels * 4);
        for y in 0..usize::from(height) {
            let row = if header[17] & 32 == 0 {
                usize::from(height) - 1 - y
            } else {
                y
            };
            for p in bytes[row * stride..(row + 1) * stride].chunks_exact(channels) {
                if channels == 1 {
                    data.extend([p[0], p[0], p[0], 255]);
                } else {
                    data.extend([p[2], p[1], p[0], p.get(3).copied().unwrap_or(255)]);
                }
            }
        }
        Ok(Self {
            width,
            height,
            data,
        })
    }
    fn save(&self, path: &Path) -> Result<()> {
        let mut encoder = png::Encoder::new(
            BufWriter::new(fs::File::create(path)?),
            self.width.into(),
            self.height.into(),
        );
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Default);
        encoder.set_filter(png::FilterType::NoFilter);
        let mut writer = encoder.write_header()?;
        writer.write_image_data(&self.data)?;
        writer.finish()?;
        Ok(())
    }
}
pub struct Material {
    color: [f64; 4],
    maps: HashMap<String, PathBuf>,
}
impl Default for Material {
    fn default() -> Self {
        Self {
            color: [0.6, 0.6, 0.6, 1.],
            maps: HashMap::new(),
        }
    }
}
pub fn load(path: &Path) -> Result<HashMap<String, Material>> {
    let mut materials = HashMap::new();
    let mut current = None;
    let mut lookup = HashMap::new();
    for file in files(path.parent().ok_or("missing parent")?, &["tga", "TGA"], &[])? {
        lookup.insert(
            file.file_name()
                .ok_or("missing file name")?
                .to_string_lossy()
                .to_lowercase(),
            file,
        );
    }
    for line in String::from_utf8_lossy(&fs::read(path)?).lines() {
        let mut words = line.split_whitespace();
        let Some(kind) = words.next() else {
            continue;
        };
        if kind == "newmtl" {
            current = Some(
                materials
                    .entry(words.next().ok_or("missing material name")?.to_owned())
                    .or_insert(Material {
                        color: [0.8, 0.8, 0.8, 1.],
                        ..Material::default()
                    }),
            );
        } else if let Some(mat) = current.as_mut() {
            if kind == "Kd" {
                for x in &mut mat.color[..3] {
                    *x = words.next().ok_or("missing colour")?.parse()?;
                }
            } else if let Some(file) = words
                .last()
                .and_then(|s| s.rsplit(['\\', '/']).next())
                .and_then(|s| lookup.get(&s.to_lowercase()))
            {
                mat.maps.insert(kind.into(), file.clone());
            }
        }
    }
    Ok(materials)
}
#[derive(Default)]
pub struct Textures {
    pub images: Vec<Value>,
    pub entries: Vec<Value>,
    alpha: HashMap<String, bool>,
}
impl Textures {
    fn add(&mut self, uri: &str) -> Value {
        let source = self
            .images
            .iter()
            .position(|i| i["uri"] == uri)
            .unwrap_or_else(|| {
                self.images.push(json!({"uri":uri}));
                self.images.len() - 1
            });
        self.entries.push(json!({"source":source}));
        json!({"index":self.entries.len()-1})
    }
    fn map(&mut self, path: &PathBuf, out: &Path) -> Result<(Value, bool)> {
        let uri = format!(
            "textures/{}.png",
            path.file_stem().ok_or("missing name")?.to_string_lossy()
        );
        if !self.alpha.contains_key(&uri) {
            let image = Image::load(path)?;
            let alpha = image
                .data
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|p| p[3] < 250)
                .count()
                * 200
                > image.data.len() / 4;
            image.save(&out.join(&uri))?;
            self.alpha.insert(uri.clone(), alpha);
        }
        Ok((self.add(&uri), self.alpha[&uri]))
    }
    pub fn material(&mut self, name: &str, mat: &Material, out: &Path) -> Result<Value> {
        let double = matches!(
            name,
            "leaf"
                | "Material__57"
                | "chain"
                | "fabric_a"
                | "fabric_c"
                | "fabric_d"
                | "fabric_e"
                | "fabric_f"
                | "fabric_g"
        );
        let mut value = json!({"name":name,"doubleSided":double,"alphaMode":"OPAQUE"});
        let mut pbr = json!({"metallicFactor":0.0,"roughnessFactor":1.0});
        if let Some(path) = mat.maps.get("map_Kd") {
            let (texture, mask) = self.map(path, out)?;
            pbr["baseColorTexture"] = texture;
            if mask {
                value["alphaMode"] = json!("MASK");
                value["alphaCutoff"] = json!(0.5);
            }
        } else {
            pbr["baseColorFactor"] = json!(mat.color);
        }
        if let Some(path) = mat.maps.get("map_bump") {
            value["normalTexture"] = self.map(path, out)?.0;
        }
        let metal = mat.maps.get("map_Ka").map(Image::load).transpose()?;
        let rough = mat
            .maps
            .get("map_Ns")
            .or_else(|| mat.maps.get("map_NS"))
            .map(Image::load)
            .transpose()?;
        if let Some(src) = metal.as_ref().or(rough.as_ref()) {
            let mut data = Vec::with_capacity(src.data.len());
            for i in (0..src.data.len()).step_by(4) {
                let channel = |img: &Option<Image>, default| -> Result<u8> {
                    match img {
                        Some(x) => Ok(*x.data.get(i).ok_or("mismatched texture sizes")?),
                        None => Ok(default),
                    }
                };
                data.extend([0, channel(&rough, 255)?, channel(&metal, 0)?, 255]);
            }
            if name.contains(['/', '\\']) {
                return Err("invalid texture name".into());
            }
            let uri = format!("textures/{name}_metalrough.png");
            Image {
                width: src.width,
                height: src.height,
                data,
            }
            .save(&out.join(&uri))?;
            pbr["metallicFactor"] = json!(1.0);
            pbr["metallicRoughnessTexture"] = self.add(&uri);
        }
        value["pbrMetallicRoughness"] = pbr;
        Ok(value)
    }
}

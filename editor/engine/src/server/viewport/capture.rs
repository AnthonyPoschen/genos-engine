use super::Worlds;
use crate::{server::nonce, wire};
use genos_mcp::{
    json::{self, int, object, string, Value},
    ProjectPicture, ProjectSession,
};
use genos_render::{Antialias, Renderer};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

struct Target {
    token: String,
    path: PathBuf,
    preview: bool,
    renderer: Renderer,
}

#[derive(Default)]
pub(super) struct Captures(Vec<Target>);

impl Captures {
    pub fn bytes(&self) -> u64 {
        self.0.iter().map(|t| t.renderer.device_bytes()).sum()
    }
    pub fn len(&self) -> u64 {
        u64::try_from(self.0.len()).unwrap_or(u64::MAX)
    }
    pub fn release(&mut self, token: &str) {
        self.0.retain(|t| t.token != token);
    }

    fn target(
        &mut self,
        token: &str,
        picture: &ProjectPicture,
        width: u32,
        height: u32,
    ) -> Result<&mut Renderer, String> {
        let matching = self
            .0
            .iter()
            .position(|t| t.token == token && t.path == picture.path);
        let existing = matching.map(|i| self.0.remove(i)).filter(|t| {
            t.preview == picture.preview
                && t.renderer.width() == width
                && t.renderer.height() == height
        });
        let target = if let Some(existing) = existing {
            existing
        } else {
            if self.0.len() >= 2 {
                self.0.remove(0);
            }
            let renderer = Renderer::open_offscreen(width, height)
                .map_err(|e| format!("Vulkan capture unavailable: {e}"))?;
            Target {
                token: token.to_owned(),
                path: picture.path.clone(),
                preview: picture.preview,
                renderer,
            }
        };
        self.0.push(target);
        self.0
            .last_mut()
            .map(|t| &mut t.renderer)
            .ok_or_else(|| "no capture target".into())
    }

    pub fn take(
        &mut self,
        root: &Path,
        token: &str,
        client: &str,
        session: &ProjectSession,
        params: &Value,
        worlds: &mut Worlds,
    ) -> Result<Value, String> {
        let args = params.get("arguments").ok_or("missing capture arguments")?;
        let Value::Object(fields) = args else {
            return Err("expected capture arguments".into());
        };
        if let Some((key, _)) = fields
            .iter()
            .find(|(k, _)| !matches!(k.as_str(), "width" | "height" | "scene" | "aa"))
        {
            return Err(format!("unknown capture field {key}"));
        }
        let extent = |key, default, limit| match args.get(key) {
            None => Ok(default),
            Some(v) => v
                .as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .filter(|v| (64..=limit).contains(v))
                .ok_or_else(|| format!("{key} must be between 64 and {limit}")),
        };
        let (width, height) = (extent("width", 960, 1920)?, extent("height", 540, 1080)?);
        let aa = match args.get("aa") {
            None => super::preferences::Preferences::load(None).antialias(),
            Some(value) => Antialias::parse(value.as_str().ok_or("aa must be a string")?)?,
        };
        let scene = args
            .get("scene")
            .map(|_| wire::text(args, "scene"))
            .transpose()?;
        let picture = session.picture(scene.as_deref())?;
        let renderer = self.target(token, &picture, width, height)?;
        let mut camera = picture.camera.clone();
        let world = worlds.get(&picture, &mut camera, None, None)?;
        renderer.set_antialias(aa);
        if matches!(aa, Antialias::Taa | Antialias::Fsr | Antialias::Dlaa) {
            const WARMUP_FRAMES: usize = 16;
            for _ in 0..WARMUP_FRAMES {
                renderer.draw(world, &camera, false)?;
            }
        }
        let pixels = renderer
            .draw(world, &camera, true)?
            .ok_or("no pixels returned from GPU")?;
        let rgb: Vec<u8> = pixels
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|b| [b[2], b[1], b[0]])
            .collect();
        let png = genos_load::encode_rgb(width, height, &rgb);
        let path = save(root, client, &png)?;
        let meta = object([
            ("path", string(path.display().to_string())),
            ("scene", string(picture.path.display().to_string())),
            ("client", string(client)),
            ("aa", string(aa.name())),
            (
                "revision",
                int(i64::try_from(picture.revision).map_err(|e| e.to_string())?),
            ),
            ("preview", json::bool(picture.preview)),
            ("camera", genos_mcp::camera_value(&picture.camera)),
            ("width", int(i64::from(width))),
            ("height", int(i64::from(height))),
        ]);
        Ok(genos_mcp::tool_image(&png, json::encode(&meta)))
    }
}

fn save(root: &Path, client: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    let mut dir = root.to_owned();
    for segment in ["genos-debug", "project-server", "captures", client] {
        dir.push(segment);
        if !dir.exists() {
            fs::DirBuilder::new()
                .mode(0o700)
                .create(&dir)
                .map_err(|e| e.to_string())?;
        }
        if dir.canonicalize().ok().as_ref() != Some(&dir) {
            return Err("invalid capture directory".into());
        }
    }
    let path = dir.join(format!("{}.png", nonce()?));
    OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&path)
        .and_then(|mut file| file.write_all(bytes))
        .map_err(|e| e.to_string())?;
    Ok(path)
}

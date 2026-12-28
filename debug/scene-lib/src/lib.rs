#![expect(clippy::as_conversions, reason = "TODO(lint-2026-10-14): pre-existing cast. docs/LINT_RULES.md")]
#![expect(clippy::cast_possible_truncation, reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md")]
#![expect(clippy::cast_sign_loss, reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md")]
#![expect(clippy::missing_errors_doc, reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md")]
#![expect(clippy::missing_panics_doc, reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md")]
#![expect(clippy::must_use_candidate, reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md")]
#![cfg_attr(test, expect(clippy::panic, reason = "a test aborts when a fixture fails"))]
#![expect(clippy::struct_excessive_bools, reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md")]
#![expect(clippy::too_many_lines, reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md")]
#![expect(clippy::unwrap_used, reason = "TODO(lint-2026-10-14): pre-existing. docs/LINT_RULES.md")]

//! Shared scene files for the per-system debug binaries.
//!
//! Each file in `debug/scenes/` is one named scene. A binary loads the directory,
//! offers the names at startup and from its menu, and builds its own world from
//! the record. The files stay data: this crate does not open a window or a device.

use std::path::{Path, PathBuf};

use genos_foliage::Wind;
use genos_scene::EngineSettings;

mod water;

/// Where a checkpoint stands, in metres, and where it looks.
#[derive(Clone, Debug, PartialEq)]
pub struct Checkpoint {
    pub name: String,
    pub eye: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
}

/// A directional sun. `direction` is the way the rays travel.
#[derive(Clone, Debug, PartialEq)]
pub struct Sun {
    pub direction: [f32; 3],
    pub color: [f32; 3],
}

/// A point lamp.
#[derive(Clone, Debug, PartialEq)]
pub struct Lamp {
    pub position: [f32; 3],
    pub color: [f32; 3],
}

/// The stress building, driven by `genos-stress`'s stage.
#[derive(Clone, Debug, PartialEq)]
pub struct StressSpec {
    pub scale: String,
    pub lights: usize,
    pub dynamic: u32,
    pub layout: String,
    pub time: f32,
    pub freeze_sun: bool,
    pub still_boxes: bool,
    pub still_lamps: bool,
    pub sky: bool,
}

/// One height field. Its vertical interval selects the active floor at
/// the camera's world height. The translation applies to decoded heights.
#[derive(Clone, Debug, PartialEq)]
pub struct TerrainSource {
    pub path: String,
    /// Each packed square refines one patch of this source.
    pub insets: Vec<String>,
    pub active_y: std::ops::Range<f32>,
    pub offset_y: f32,
}

/// An editor vehicle parked at a terrain checkpoint. The setup uses the
/// vehicle preview's JSON fields with paths relative to the scene.
#[derive(Clone, Debug, PartialEq)]
pub struct TerrainVehicle {
    pub checkpoint: String,
    pub setup: String,
}

/// Placement in world meters. The terrain supplies the root elevation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TerrainTree {
    pub x: f32,
    pub z: f32,
    pub height: f32,
    pub seed: u32,
}

impl TerrainTree {
    pub fn new(x: f32, z: f32, height: f32, seed: u32) -> Result<Self, String> {
        if !x.is_finite() || !z.is_finite() || !height.is_finite() || height < 0.1 {
            return Err("expected finite tree coordinates and a height of at least 0.1 m".into());
        }
        Ok(Self { x, z, height, seed })
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TerrainFoliage {
    pub grass: Option<String>,
    pub trees: Vec<TerrainTree>,
    pub wind: Option<Wind>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TerrainDetail {
    pub path: String,
    pub span_mm: u16,
}

/// What the file asks the binary to build.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Stress(StressSpec),
    /// A `.rhai` scene, path relative to the repository root.
    Rhai { path: String },
    /// A mesh-workbench workspace directory, relative to the repository root
    /// unless it is absolute, on a ground plane under the lamps the file names.
    Mesh {
        workspace: String,
        sun: Option<Sun>,
        sky: Option<[f32; 3]>,
        lamps: Vec<Lamp>,
    },
    /// Height fields in world cells. Data and the optional repeating
    /// detail texture are relative to the declaring scene file.
    Terrain {
        sources: Vec<TerrainSource>,
        spacing_m: f32,
        detail: Option<TerrainDetail>,
        models: Vec<String>,
        scenery_cells: Option<u16>,
        vehicle: Option<TerrainVehicle>,
        foliage: TerrainFoliage,
        sun: Option<Sun>,
        sky: Option<[f32; 3]>,
        lamps: Vec<Lamp>,
    },
    /// A glTF file, path relative to the repository root, plus the lamps the
    /// file names. The analytic floor is not part of the model.
    Gltf {
        path: String,
        sun: Option<Sun>,
        sky: Option<[f32; 3]>,
        lamps: Vec<Lamp>,
    },
}

/// What `--check` demands. The named checkpoint is the view. `min_mean` is that
/// picture's luma floor (0–255). Scenes do not share one floor.
#[derive(Clone, Debug, PartialEq)]
pub struct Check {
    pub checkpoint: String,
    pub min_mean: f32,
}

/// One scene file.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    pub review: String,
    pub checkpoints: Vec<Checkpoint>,
    pub check: Check,
    pub kind: Kind,
    /// The file's `hdr KEY VALUE` lines, in file order. Each pair is a key and
    /// a value `genos_scene::HdrSettings::set_key` takes. The program lays them
    /// over the lighting preset's HDR defaults.
    pub hdr: Vec<(String, String)>,
    /// Horizontal extinction in inverse kilometres. Zero keeps legacy scenes unchanged.
    pub atmosphere_per_km: f32,
    pub clouds: [f32; 4],
    pub climate: Option<String>,
    /// The file the scene was read from. `None` for text that was never a file.
    pub path: Option<PathBuf>,
    /// The objects the edit session saved into the file (`model`, `material`,
    /// `slot` and `solid` lines). They are read and checked; a load does not
    /// place them yet.
    pub saved: genos_scene::saved::SavedObjects,
    /// Water regions in file order, in world metres.
    pub water: genos_scene::water::Water,
    /// Field edits to apply after the scene builds its objects.
    pub overrides: genos_scene::saved::Overrides,
}

impl Entry {
    pub fn checkpoint(&self, name: &str) -> Option<&Checkpoint> {
        self.checkpoints.iter().find(|c| c.name == name)
    }
}

/// The scene a binary opens when no scene was named: the lighting stress
/// building.
pub const DEFAULT_SCENE: &str = "lighting-stress";

/// The name a scene file is stored under. `stress` is the old name of the
/// lighting stress scene: it still opens that scene and logs a warning once.
pub fn canonical(name: &str) -> &str {
    static WARNED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if name == "stress" {
        if !WARNED.swap(true, std::sync::atomic::Ordering::Relaxed) {
            eprintln!("scene name stress is deprecated; use {DEFAULT_SCENE}");
        }
        return DEFAULT_SCENE;
    }
    name
}

/// `debug/scene-lib/../../` is the repository root.
pub fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// `debug/scenes/`, next to this crate.
pub fn scenes_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../scenes")
}

/// Every `*.scene` file in `dir`, in file-name order.
pub fn load_dir(dir: &Path) -> Result<Vec<Entry>, String> {
    let mut paths = Vec::new();
    for item in std::fs::read_dir(dir).map_err(|err| format!("{}: {err}", dir.display()))? {
        let item = item.map_err(|err| err.to_string())?;
        let path = item.path();
        if path.extension().and_then(|e| e.to_str()) == Some("scene") {
            paths.push(path);
        }
    }
    paths.sort();
    paths.iter().map(|path| parse_path(path)).collect()
}

/// Parse one scene file. The file name is only used in errors.
pub fn parse_path(path: &Path) -> Result<Entry, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|err| format!("{}: {err}", path.display()))?;
    let mut entry = parse_str(&text).map_err(|err| format!("{}: {err}", path.display()))?;
    entry.path = Some(path.to_path_buf());
    Ok(entry)
}

/// `(key, value)` of an `hdr KEY VALUE` line, already trimmed. `None` for any
/// other line. A comment is not an hdr line.
fn hdr_line(line: &str) -> Option<(&str, &str)> {
    let rest = line.trim().strip_prefix("hdr")?;
    if !rest.is_empty() && !rest.starts_with(char::is_whitespace) {
        return None;
    }
    let rest = rest.trim();
    Some(rest.split_once(char::is_whitespace).map_or((rest, ""), |(key, value)| (key, value.trim())))
}

/// The scene text with its look replaced: every `hdr` line is removed and the
/// look of `settings` (`genos_scene::HDR_LOOK_KEYS`) is appended, one
/// `hdr KEY VALUE` line per key. Every other line and comment stays byte for
/// byte. The second value is the lines that were appended.
pub fn with_hdr_look(text: &str, settings: &genos_scene::HdrSettings) -> (String, Vec<String>) {
    let mut out = String::with_capacity(text.len() + 512);
    for line in text.split_inclusive('\n') {
        if hdr_line(line).is_none() {
            out.push_str(line);
        }
    }
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    let lines: Vec<String> = settings
        .look_pairs()
        .into_iter()
        .map(|(key, value)| format!("hdr {key} {value}"))
        .collect();
    for line in &lines {
        out.push_str(line);
        out.push('\n');
    }
    (out, lines)
}

/// Write the look of `settings` into the scene file at `path`
/// ([`with_hdr_look`]). The new text goes to a temporary file beside `path`,
/// which is then renamed over it, so a reader never sees half a file. Returns
/// the lines written.
pub fn save_hdr_look(path: &Path, settings: &genos_scene::HdrSettings) -> Result<Vec<String>, String> {
    let text = std::fs::read_to_string(path).map_err(|err| format!("{}: {err}", path.display()))?;
    let (next, lines) = with_hdr_look(&text, settings);
    replace_scene_text(path, &next)?;
    Ok(lines)
}

/// Validate the new scene, then replace the file in one rename and retain its permissions.
///
/// # Errors
/// Invalid scene text, a missing or read-only file, or a failed write leaves the file intact.
pub fn replace_scene_text(path: &Path, next: &str) -> Result<(), String> {
    use std::io::Write;

    parse_str(next).map_err(|err| format!("{}: {err}", path.display()))?;
    let failure = |err: std::io::Error| format!("{}: {err}", path.display());
    let target = path.canonicalize().map_err(failure)?;
    let permissions = target.metadata().map_err(failure)?.permissions();
    if permissions.readonly() {
        return Err(format!("{} is read-only", path.display()));
    }
    std::fs::OpenOptions::new().write(true).open(&target).map_err(failure)?;
    let name = target.file_name().and_then(|name| name.to_str())
        .ok_or_else(|| format!("{}: not a file name", path.display()))?;
    let temporary = target.with_file_name(format!(".{name}.{}.tmp", std::process::id()));
    let mut file = std::fs::File::create_new(&temporary).map_err(failure)?;
    let result = file.set_permissions(permissions).and_then(|()| file.write_all(next.as_bytes()));
    drop(file);
    result.and_then(|()| std::fs::rename(&temporary, target)).map_err(|err| {
        let _ = std::fs::remove_file(&temporary);
        failure(err)
    })
}

/// Parse the scene text. See `docs/systems/debugging.md` for the lines.
pub fn parse_str(text: &str) -> Result<Entry, String> {
    let mut name = None;
    let mut kind = None;
    let mut review = String::new();
    let mut checkpoints = Vec::new();
    let mut scale = "small".to_string();
    let mut lights = 5usize;
    let mut dynamic = 50u32;
    let mut layout = "spread".to_string();
    let mut time = 0.25f32;
    let mut freeze_sun = false;
    let mut still_boxes = false;
    let mut still_lamps = false;
    let mut sky_on = true;
    let mut rhai = None;
    let mut gltf = None;
    let mut terrains = Vec::new();
    let mut terrain_spacing = None;
    let mut scenery_cells = None;
    let mut detail = None;
    let mut terrain_models = Vec::new();
    let mut vehicle = None;
    let mut foliage = TerrainFoliage::default();
    let mut workspace = None;
    let mut sun = None;
    let mut sky = None;
    let mut lamps = Vec::new();
    let mut check = None;
    let mut hdr = Vec::new();
    let mut atmosphere_per_km = 0.;
    let mut clouds = [0., 0., 1200., 0.];
    let mut climate = None;
    // Each pair is tried on a scratch value, so a bad key or a bad value is
    // refused here, with its line.
    let mut hdr_scratch = genos_scene::HdrSettings::legacy_bytes();
    let mut saved = genos_scene::saved::SavedObjects::default();
    let mut water = genos_scene::water::Water::new();
    let mut overrides = genos_scene::saved::Overrides::default();

    for (number, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let key = parts.next().unwrap();
        let rest: Vec<&str> = parts.collect();
        let at = |n: usize| -> Result<f32, String> {
            rest.get(n)
                .ok_or_else(|| format!("line {}: {key} is short", number + 1))?
                .parse()
                .map_err(|_| format!("line {}: bad number in {key}", number + 1))
        };
        match key {
            "name" => name = Some(join(&rest)),
            "kind" => kind = Some(join(&rest)),
            "review" => {
                if !review.is_empty() {
                    review.push(' ');
                }
                review.push_str(&join(&rest));
            }
            "scale" => scale = join(&rest),
            "lights" => lights = at(0)? as usize,
            "dynamic" => dynamic = at(0)? as u32,
            "layout" => layout = join(&rest),
            "time" => time = at(0)?,
            "freeze-sun" => freeze_sun = true,
            "still-boxes" => still_boxes = true,
            "still-lamps" => still_lamps = true,
            "no-sky" => sky_on = false,
            "rhai" => rhai = Some(join(&rest)),
            "terrain" if !rest.is_empty() => terrains.push(TerrainSource {
                path: join(&rest),
                insets: Vec::new(),
                active_y: f32::MIN..f32::MAX,
                offset_y: 0.0,
            }),
            "terrain-level" if rest.len() >= 4 => {
                let (low, high, offset_y) = (at(0)?, at(1)?, at(2)?);
                if ![low, high, offset_y].iter().all(|v| v.is_finite()) || low >= high {
                    return Err(format!("line {}: invalid terrain-level bounds or offset", number + 1));
                }
                terrains.push(TerrainSource {
                    path: join(&rest[3..]),
                    insets: Vec::new(),
                    active_y: low..high,
                    offset_y,
                });
            }
            "terrain-inset" if !rest.is_empty() => {
                let source = terrains.last_mut().ok_or_else(|| {
                    format!("line {}: terrain-inset needs a preceding terrain or terrain-level", number + 1)
                })?;
                source.insets.push(join(&rest));
            }
            "terrain-stream-cells" => {
                let cells = rest.first().and_then(|s| s.parse::<u16>().ok());
                if scenery_cells.is_some() || rest.len() != 1 || cells.is_none_or(|n| n == 0) {
                    return Err(format!("line {}: specify terrain-stream-cells once as a positive integer", number + 1));
                }
                scenery_cells = cells;
            }
            "terrain-spacing" => {
                let spacing = at(0)?;
                if terrain_spacing.is_some() || rest.len() != 1 || !spacing.is_finite() || spacing <= 0.0 {
                    return Err(format!("line {}: specify terrain-spacing once in positive metres", number + 1));
                }
                terrain_spacing = Some(spacing);
            }
            "terrain-vehicle" => {
                let Some((checkpoint, setup)) = line[key.len()..].trim_start().split_once(char::is_whitespace) else {
                    return Err(format!("line {}: expected terrain-vehicle CHECKPOINT JSON", number + 1));
                };
                if vehicle.is_some() {
                    return Err(format!("line {}: only one terrain-vehicle is supported", number + 1));
                }
                vehicle = Some(TerrainVehicle {
                    checkpoint: checkpoint.to_owned(),
                    setup: setup.trim_start().to_owned(),
                });
            }
            "terrain-model" if !rest.is_empty() => terrain_models.push(join(&rest)),
            "terrain-grass" => {
                if rest.is_empty() || foliage.grass.is_some() {
                    return Err(format!("line {}: expected one terrain-grass PATH", number + 1));
                }
                foliage.grass = Some(join(&rest));
            }
            "terrain-tree" => {
                let [_, _, _, seed] = rest[..] else {
                    return Err(format!("line {}: expected terrain-tree X Z HEIGHT SEED", number + 1));
                };
                let seed = seed.parse().map_err(|_| format!("line {}: invalid tree seed", number + 1))?;
                let tree = TerrainTree::new(at(0)?, at(1)?, at(2)?, seed)
                    .map_err(|err| format!("line {}: {err}", number + 1))?;
                foliage.trees.push(tree);
            }
            "terrain-wind" => {
                if foliage.wind.is_some() || rest.len() != 5 {
                    return Err(format!("line {}: expected one terrain-wind VX VY VZ GUST SEED", number + 1));
                }
                let mut wind = Wind::default();
                for (field, value) in ["x", "y", "z", "gust", "seed"].into_iter().zip(rest) {
                    wind.set_key(field, value).map_err(|err| format!("line {}: {err}", number + 1))?;
                }
                foliage.wind = Some(wind);
            }
            "terrain-detail" if detail.is_none() => {
                detail = Some(parse_terrain_detail(number + 1, &rest)?);
            }
            "gltf" => gltf = Some(join(&rest)),
            "workspace" => workspace = Some(join(&rest)),
            "checkpoint" => checkpoints.push(parse_checkpoint(number + 1, &rest)?),
            "check" => {
                if check.is_some() {
                    return Err(format!("line {}: check is already set", number + 1));
                }
                check = Some(parse_check(number + 1, &rest)?);
            }
            "sun" => {
                sun = Some(Sun {
                    direction: [at(0)?, at(1)?, at(2)?],
                    color: [at(3)?, at(4)?, at(5)?],
                });
            }
            "climate" => {
                if rest.len() != 1 || climate.is_some() {
                    return Err(format!("line {}: expected one climate path", number + 1));
                }
                climate = Some(rest[0].to_owned());
            }
            "clouds" => {
                clouds = [at(0)?, at(1)?, at(2)?, at(3)?];
                if rest.len() != 4 || !clouds.iter().all(|v| v.is_finite())
                    || !(0.0..=20000.0).contains(&clouds[2]) || !(0.0..=1.0).contains(&clouds[3]) {
                    return Err(format!("line {}: expected clouds X Z BASE_M COVER", number + 1));
                }
            }
            "atmosphere" => {
                atmosphere_per_km = at(0)?;
                if rest.len() != 1 || !(0.0..=100.0).contains(&atmosphere_per_km) {
                    return Err(format!("line {}: expected atmosphere in 0..=100 /km", number + 1));
                }
            }
            "sky" => sky = Some([at(0)?, at(1)?, at(2)?]),
            "lamp" => lamps.push(Lamp {
                position: [at(0)?, at(1)?, at(2)?],
                color: [at(3)?, at(4)?, at(5)?],
            }),
            "hdr" => {
                let [key, value] = rest[..] else {
                    return Err(format!("line {}: hdr is 'hdr KEY VALUE'", number + 1));
                };
                hdr_scratch
                    .set_key(key, value)
                    .map_err(|err| format!("line {}: {err}", number + 1))?;
                hdr.push((key.to_string(), value.to_string()));
            }
            "water" => water::add(&mut water, &rest).map_err(|err| format!("line {}: {err}", number + 1))?,
            "override" => overrides.push(&rest).map_err(|err| format!("line {}: {err}", number + 1))?,
            key if genos_scene::saved::KEYS.contains(&key) => saved.push(key, &rest).map_err(|err| format!("line {}: {err}", number + 1))?,
            other => return Err(format!("line {}: unknown key {other}", number + 1)),
        }
    }

    let name = name.ok_or("scene has no name")?;
    if kind.as_deref() != Some("terrain")
        && (!terrains.is_empty() || detail.is_some() || !terrain_models.is_empty() || terrain_spacing.is_some() || scenery_cells.is_some()
            || vehicle.is_some() || foliage != TerrainFoliage::default())
    {
        return Err("terrain settings need kind terrain".into());
    }
    if let Some(car) = &vehicle {
        if !checkpoints.iter().any(|view| view.name == car.checkpoint) {
            return Err(format!("{name} terrain-vehicle names unknown checkpoint {}", car.checkpoint));
        }
    }
    let kind = match kind.as_deref() {
        Some("terrain") if terrains.is_empty() => return Err("terrain scene needs a terrain path".into()),
        Some("terrain") => Kind::Terrain {
            sources: terrains, spacing_m: terrain_spacing.unwrap_or(1.0), detail, models: terrain_models, scenery_cells, vehicle, foliage, sun, sky, lamps,
        },
        Some("stress") => Kind::Stress(StressSpec {
            scale,
            lights,
            dynamic,
            layout,
            time,
            freeze_sun,
            still_boxes,
            still_lamps,
            sky: sky_on,
        }),
        Some("rhai") => Kind::Rhai {
            path: rhai.ok_or("rhai scene needs a rhai path")?,
        },
        Some("gltf") => Kind::Gltf {
            path: gltf.ok_or("gltf scene needs a gltf path")?,
            sun,
            sky,
            lamps,
        },
        Some("mesh") => Kind::Mesh {
            workspace: workspace.ok_or("mesh scene needs a workspace path")?,
            sun,
            sky,
            lamps,
        },
        Some(other) => return Err(format!("unknown kind {other}")),
        None => return Err("scene has no kind".into()),
    };
    if checkpoints.is_empty() {
        return Err(format!("{name} has no checkpoint"));
    }
    let check = check.ok_or_else(|| format!("{name} has no check"))?;
    if !checkpoints.iter().any(|c| c.name == check.checkpoint) {
        return Err(format!(
            "{name} check names unknown checkpoint {}",
            check.checkpoint
        ));
    }
    Ok(Entry {
        name,
        review,
        checkpoints,
        check,
        kind,
        hdr,
        atmosphere_per_km,
        clouds,
        climate,
        path: None,
        saved,
        water,
        overrides,
    })
}

/// `check CHECKPOINT mean MIN`. MIN is the luma floor for that checkpoint.
fn parse_check(line: usize, rest: &[&str]) -> Result<Check, String> {
    if rest.len() != 3 || rest[1] != "mean" {
        return Err(format!(
            "line {line}: check is 'check CHECKPOINT mean MIN'"
        ));
    }
    let min_mean = num(line, rest[2])?;
    if min_mean < 0.0 {
        return Err(format!("line {line}: check mean is negative"));
    }
    Ok(Check {
        checkpoint: rest[0].to_string(),
        min_mean,
    })
}

fn join(parts: &[&str]) -> String {
    parts.join(" ")
}

fn parse_terrain_detail(line: usize, parts: &[&str]) -> Result<TerrainDetail, String> {
    let invalid = || format!("line {line}: expected terrain-detail PATH [span-mm=1..1000]");
    let option_start = parts.iter().position(|word| word.starts_with("span-mm=")).unwrap_or(parts.len());
    let (path, option) = parts.split_at(option_start);
    if path.is_empty() {
        return Err(invalid());
    }
    let span_mm = match option {
        [] => 16,
        [value] => value.strip_prefix("span-mm=")
            .and_then(|s| s.parse::<u16>().ok())
            .filter(|n| (1..=1000).contains(n))
            .ok_or_else(invalid)?,
        _ => return Err(invalid()),
    };
    Ok(TerrainDetail { path: join(path), span_mm })
}

fn parse_checkpoint(line: usize, rest: &[&str]) -> Result<Checkpoint, String> {
    if rest.len() < 5 {
        return Err(format!("line {line}: checkpoint is short"));
    }
    let name = rest[0].to_string();
    let eye = [
        num(line, rest[1])?,
        num(line, rest[2])?,
        num(line, rest[3])?,
    ];
    let (yaw, pitch) = match rest[4] {
        "yaw" => {
            let yaw = num(line, rest.get(5).copied().unwrap_or(""))?;
            let pitch = if rest.get(6) == Some(&"pitch") {
                num(line, rest.get(7).copied().unwrap_or(""))?
            } else {
                0.0
            };
            (yaw, pitch)
        }
        "look" => {
            let target = [
                num(line, rest.get(5).copied().unwrap_or(""))?,
                num(line, rest.get(6).copied().unwrap_or(""))?,
                num(line, rest.get(7).copied().unwrap_or(""))?,
            ];
            look_yaw_pitch(eye, target)
        }
        _ => return Err(format!("line {line}: checkpoint needs yaw or look")),
    };
    Ok(Checkpoint {
        name,
        eye,
        yaw,
        pitch,
    })
}

fn num(line: usize, text: &str) -> Result<f32, String> {
    text.parse()
        .map_err(|_| format!("line {line}: bad number {text}"))
}

/// yaw = atan2(dx, -dz), pitch = asin(dy / len). Yaw 0 looks down -Z.
pub fn look_yaw_pitch(eye: [f32; 3], target: [f32; 3]) -> (f32, f32) {
    let d = [
        target[0] - eye[0],
        target[1] - eye[1],
        target[2] - eye[2],
    ];
    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(1.0e-8);
    let pitch = (d[1] / len).clamp(-1.0, 1.0).asin();
    let yaw = d[0].atan2(-d[2]);
    (yaw, pitch)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn incomplete_or_invalid_water_reports_the_scene_line() {
        for row in [
            "water appearance 0 0.4 0.6 0.2 1\nwater ocean 0 10",
            "water ocean 2 50 0 1 0.1 8 1",
            "water lake 8 3 0 0 5 0 5 5 2",
            "water lake 8 3 0 0 5 0 NaN 5",
            "water river 0 8 0 10 3 2 20 7 0 8 3",
            "water river 0 8 0 10 3 2 20 7 0 -8 3 2",
        ] {
            let error = parse_str(&format!("name valley\n{row}\nkind stress\ncheckpoint open 0 1 0 yaw 0\ncheck open mean 1\n"))
                .unwrap_err();
            assert!(error.starts_with("line 2:"), "{row}: {error}");
        }
    }

    #[test]
    fn water_appearance_follows_the_river_over_the_lake_and_ocean() -> Result<(), String> {
        use genos_scene::water::{WaterAppearance, WidePos};

        let entry = parse_str(
            "name valley\nkind stress\n\
             water lake 6 3 0 0 10 0 10 10 0 10\n\
             water appearance 0 0.1 0.2 0.3 2\n\
             water river 0 6 5 2 2 1 10 5 5 2 2 1\n\
             water appearance 1 0.8 0.6 0.2 1\n\
             water ocean 0 10\n\
             water appearance 1 0.4 0.3 0.1 0.5\n\
             checkpoint open 0 1 0 yaw 0\ncheck open mean 1\n",
        )?;
        let at = |z| {
            entry
                .water
                .sample(WidePos::new(5.0, 10.0, z), 0.0)
                .and_then(|hit| entry.water.appearance(hit.region))
        };
        assert_eq!(
            at(5.0),
            Some(WaterAppearance {
                color: [0.4, 0.3, 0.1],
                clarity: 0.5,
            })
        );
        assert_eq!(
            at(8.0),
            Some(WaterAppearance {
                color: [0.1, 0.2, 0.3],
                clarity: 2.0,
            })
        );
        assert_eq!(at(11.0), Some(WaterAppearance::default()));
        Ok(())
    }

    #[test]
    fn malformed_water_appearance_reports_the_field_and_scene_line() {
        for (values, field) in [
            ("1 0 0 0 1", "region"),
            ("0 0 0 0", "appearance"),
            ("0 0 0 0 1 2", "appearance"),
            ("0 0 NaN 0 1", "color"),
            ("0 0 0 0 0", "clarity"),
        ] {
            let text = format!("name valley\nwater ocean 0 10\nwater appearance {values}\n");
            let error = parse_str(&text).unwrap_err();
            assert!(
                error.starts_with("line 3:") && error.contains(field),
                "{error}"
            );
        }
    }

    #[test]
    fn a_stress_file_keeps_its_checkpoints_and_a_look_at_pose() {
        let entry = parse_str(
            "name stress\nkind stress\nfreeze-sun\nreview Hall bounce.\n\
             checkpoint hall 14.5 1.7 23.5 yaw -0.3554 pitch 0.08\n\
             checkpoint corner 3.5 1.6 3.5 look 0.2 0.4 0.2\n\
             check hall mean 40\n",
        )
        .unwrap();
        assert_eq!(entry.name, "stress");
        let Kind::Stress(spec) = &entry.kind else {
            panic!("kind");
        };
        assert!(spec.freeze_sun);
        assert_eq!(spec.lights, 5);
        assert_eq!(entry.checkpoints[0].name, "hall");
        assert!((entry.checkpoints[0].pitch - 0.08).abs() < 1e-6);
        let (yaw, pitch) = look_yaw_pitch([3.5, 1.6, 3.5], [0.2, 0.4, 0.2]);
        assert!((entry.checkpoints[1].yaw - yaw).abs() < 1e-5);
        assert!((entry.checkpoints[1].pitch - pitch).abs() < 1e-5);
        assert_eq!(entry.check.checkpoint, "hall");
        assert!((entry.check.min_mean - 40.0).abs() < 1e-6);
    }

    #[test]
    fn a_scene_needs_a_check_that_names_one_of_its_checkpoints() {
        let missing = parse_str(
            "name room\nkind rhai\nrhai examples/stress/scenes/room.rhai\n\
             checkpoint open 0 1.7 8 look 0 1 0\n",
        );
        assert!(missing.unwrap_err().contains("has no check"));
        let unknown = parse_str(
            "name room\nkind rhai\nrhai examples/stress/scenes/room.rhai\n\
             checkpoint open 0 1.7 8 look 0 1 0\n\
             check corner mean 8\n",
        );
        assert!(unknown.unwrap_err().contains("unknown checkpoint corner"));
    }

    #[test]
    fn a_scene_holds_the_objects_the_edit_session_saved_and_a_save_keeps_its_launch_lines() {
        let objects = genos_scene::saved::SavedObjects {
            models: vec![genos_scene::saved::SavedModel {
                handle: (3, 1),
                translation: [1.0, 0.0, -2.5],
                rotation: [0.0, 0.0, 0.0, 1.0],
                scale: [1.0, 2.0, 1.0],
                asset: "assets/built/sponza/sponza.gltf".into(),
                name: "the atrium".into(),
                materials: vec![genos_scene::saved::SavedMaterial {
                    name: "stone".into(),
                    metallic: 0.0,
                    roughness: 0.75,
                    slots: vec![
                        genos_scene::saved::SavedSlot { slot: "albedo".into(), path: Some("textures/stone.png".into()) },
                        genos_scene::saved::SavedSlot { slot: "normal".into(), path: None },
                    ],
                }],
            }],
            solids: vec![genos_scene::saved::SavedSolid { handle: (7, 2), position: [4.0, 0.0, 1.0], yaw: 0.5, size: 1.0, height: 2.0 }],
        };
        let text = genos_scene::saved::merge_into(ROOM, &objects.lines());
        assert!(text.starts_with(ROOM), "the launch lines stay first: {text}");
        let entry = parse_str(&text).unwrap();
        assert_eq!(entry.saved, objects, "the saved lines read back as written");
        assert_eq!(entry.name, "room");
        // A second save replaces the objects and keeps one marker.
        let fewer = genos_scene::saved::SavedObjects { models: Vec::new(), solids: objects.solids.clone() };
        let again = genos_scene::saved::merge_into(&text, &fewer.lines());
        assert_eq!(again.matches(genos_scene::saved::MARKER).count(), 1);
        assert_eq!(parse_str(&again).unwrap().saved, fewer);
        // The older genos-scene text is read as saved lines too, without its header.
        let old = genos_scene::saved::merge_into(&format!("{ROOM}genos-scene 1\nsolid 7:2 4 0 1 0.5 1 2\n"), &fewer.lines());
        assert_eq!(parse_str(&old).unwrap().saved, fewer);
    }

    #[test]
    fn a_saved_object_line_out_of_place_is_refused_with_its_line() {
        let orphan = parse_str(&format!("{ROOM}material stone 0 0.5\n"));
        assert!(orphan.unwrap_err().contains("line 6: a material line needs a model line above it"));
        let short = parse_str(&format!("{ROOM}solid 1:1 0 0\n"));
        assert!(short.unwrap_err().contains("line 6: solid is short"));
        let nan = parse_str(&format!("{ROOM}model 1:1 0 0 0 0 0 0 1 1 1 NaN a.gltf x\n"));
        assert!(nan.unwrap_err().contains("not a finite number"));
    }

    #[test]
    fn a_scene_accepts_a_light_override_and_reports_the_line_of_a_bad_edit() {
        let text = format!("{ROOM}override light 0 color 2 1.8 1.4\n");
        let mut scene = genos_scene::load_str(include_str!("../../../examples/camera/scene.rhai")).unwrap();
        parse_str(&text).unwrap().overrides.apply(&mut scene).unwrap();
        assert_eq!(scene.light(0).color.map(f32::to_bits), [2.0, 1.8, 1.4].map(f32::to_bits));
        for bad in ["light 0 color 1 2", "solid 1 x NaN", "wall 0 size 2"] {
            let error = parse_str(&format!("{text}override {bad}\n")).unwrap_err();
            assert!(error.contains("line 7:"), "{error}");
        }
    }

    #[test]
    fn an_object_save_and_an_override_save_preserve_each_other() {
        use genos_scene::saved::{merge_into, Overrides};

        let original = format!(
            "{ROOM}# Keep the objects.\nmodel 3:1 1 0 -2 0 0 0 1 1 1 1 hall.gltf hall\n\
             material stone 0 0.75\nslot albedo stone.png\nsolid 7:2 4 0 1 0.5 1 2\n"
        );
        let edits = Overrides::parse("override solid 0 x 3").unwrap();
        let text = edits.merge_into(&original);
        assert_eq!(edits.merge_into(&text), text);
        assert_eq!(Overrides::default().merge_into(&text), original);
        let mut objects = parse_str(&text).unwrap().saved;
        objects.solids.clear();
        let updated = parse_str(&merge_into(&text, &objects.lines())).unwrap();
        assert_eq!(updated.overrides, edits);
        assert_eq!(updated.saved, objects);
    }

    #[test]
    fn the_old_stress_name_opens_the_lighting_stress_scene() {
        assert_eq!(canonical("stress"), "lighting-stress");
        assert_eq!(canonical("sponza"), "sponza");
        assert_eq!(canonical(DEFAULT_SCENE), DEFAULT_SCENE);
    }

    #[test]
    fn a_mesh_file_names_its_workspace() {
        let entry = parse_str(
            "name m\nkind mesh\nworkspace some/dir\nsky 0.1 0.2 0.3\n\
             checkpoint front 0 1 4 look 0 0 0\ncheck front mean 8\n",
        )
        .unwrap();
        let Kind::Mesh { workspace, sun, sky, lamps } = &entry.kind else {
            panic!("kind");
        };
        assert_eq!(workspace, "some/dir");
        assert_eq!((sun.is_none(), *sky, lamps.len()), (true, Some([0.1, 0.2, 0.3]), 0));
    }

    const ROOM: &str = "name room\nkind rhai\nrhai examples/stress/scenes/room.rhai\n\
                        checkpoint open 0 1.7 8 look 0 1 0\ncheck open mean 8\n";

    #[test]
    fn a_read_only_scene_refuses_a_save_and_keeps_the_file() {
        let dir = std::env::temp_dir().join(format!("genos-scene-lib-readonly-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("room.scene");
        std::fs::write(&path, ROOM).unwrap();
        let writable = path.metadata().unwrap().permissions();
        let mut protected = writable.clone();
        protected.set_readonly(true);
        std::fs::set_permissions(&path, protected).unwrap();
        let result = save_hdr_look(&path, &genos_scene::HdrSettings::legacy_bytes());
        std::fs::set_permissions(&path, writable).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(result.unwrap_err().contains("room.scene"));
        assert_eq!(text, ROOM);
    }

    #[cfg(unix)]
    #[test]
    fn a_valid_edit_replaces_a_private_scene_without_changing_its_permissions() {
        use std::os::unix::fs::PermissionsExt;

        let dir = std::env::temp_dir().join(format!("genos-scene-lib-private-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("room.scene");
        std::fs::write(&path, ROOM).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert!(replace_scene_text(&path, &format!("{ROOM}override wall 0 height NaN\n")).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), ROOM);
        replace_scene_text(&path, &format!("{ROOM}override wall 0 height 3\n")).unwrap();
        assert_eq!(parse_path(&path).unwrap().overrides.lines(), ["override wall 0 height 3"]);
        assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o600);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn hdr_lines_are_kept_in_order_and_a_bad_one_names_its_line() {
        let entry = parse_str(&format!(
            "{ROOM}hdr compensation -1\nhdr bloom_intensity 0.02\nhdr exposure_mode auto\n"
        ))
        .unwrap();
        let pairs: Vec<(&str, &str)> = entry.hdr.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        assert_eq!(
            pairs,
            [("compensation", "-1"), ("bloom_intensity", "0.02"), ("exposure_mode", "auto")]
        );
        assert!(entry.path.is_none());
        assert_eq!(parse_str(ROOM).unwrap().hdr, Vec::new());

        let key = parse_str(&format!("{ROOM}hdr glow 1\n")).unwrap_err();
        assert_eq!(key, "line 6: unknown hdr setting glow");
        let value = parse_str(&format!("{ROOM}hdr compensation -1\nhdr ev100 bright\n")).unwrap_err();
        assert_eq!(value, "line 7: ev100 needs a number, got bright");
        let short = parse_str(&format!("{ROOM}hdr bloom\n")).unwrap_err();
        assert_eq!(short, "line 6: hdr is 'hdr KEY VALUE'");
    }

    #[test]
    fn saving_a_look_replaces_the_hdr_lines_and_nothing_else() {
        let before = "# A room.\nname room\nkind rhai\nrhai examples/stress/scenes/room.rhai\n\
                      hdr compensation 3\n  # hdr is set below\n\
                      checkpoint open 0 1.7 8   look 0 1 0\n\thdr bloom off\n\
                      check open mean 8\n\n# hdrs\n";
        let kept = "# A room.\nname room\nkind rhai\nrhai examples/stress/scenes/room.rhai\n\
                    \x20 # hdr is set below\n\
                    checkpoint open 0 1.7 8   look 0 1 0\n\
                    check open mean 8\n\n# hdrs\n";
        let dir = std::env::temp_dir().join(format!("genos-scene-lib-look-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("room.scene");
        std::fs::write(&path, before).unwrap();

        let mut look = genos_scene::HdrSettings::for_preset(genos_scene::LightingPreset::High);
        look.compensation = -1.5;
        look.bloom_intensity = 0.02;
        look.transition = 2.0;
        let lines = save_hdr_look(&path, &look).unwrap();
        assert_eq!(lines.len(), genos_scene::HDR_LOOK_KEYS.len());
        assert!(lines.contains(&"hdr compensation -1.5".to_string()));
        assert!(lines.contains(&"hdr bloom on".to_string()));
        assert!(lines.contains(&"hdr transition 2".to_string()));
        assert!(!lines.iter().any(|line| {
            line.starts_with("hdr output") || line.starts_with("hdr histogram_bins") || line.starts_with("hdr legacy_bytes")
        }));

        let after = std::fs::read_to_string(&path).unwrap();
        assert_eq!(after, format!("{kept}{}\n", lines.join("\n")));
        // No temporary file is left beside it.
        let left: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|item| item.unwrap().file_name()).collect();
        assert_eq!(left, ["room.scene"]);

        // The file's lines over the preset give the look back.
        let entry = parse_path(&path).unwrap();
        assert_eq!(entry.path.as_deref(), Some(path.as_path()));
        let mut read = genos_scene::HdrSettings::for_preset(genos_scene::LightingPreset::High);
        for (key, value) in &entry.hdr {
            read.set_key(key, value).unwrap();
        }
        assert_eq!(read, look);

        // A second save changes nothing: the hdr lines do not pile up.
        save_hdr_look(&path, &look).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), after);

        // A file with no newline at its end gets one before the look.
        std::fs::write(&path, ROOM.trim_end()).unwrap();
        let lines = save_hdr_look(&path, &look).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), format!("{ROOM}{}\n", lines.join("\n")));
        std::fs::remove_dir_all(&dir).unwrap();

        let missing = save_hdr_look(&dir.join("gone.scene"), &look).unwrap_err();
        assert!(missing.contains("gone.scene"), "{missing}");
    }

    #[test]
    fn the_shipped_directory_loads() {
        let entries = load_dir(&scenes_dir()).unwrap();
        let names: Vec<_> = entries.iter().map(|e| e.name.as_str()).collect();
        assert!(names.contains(&"sponza"), "{names:?}");
        assert!(names.contains(&DEFAULT_SCENE), "{names:?}");
        assert!(!names.contains(&"stress"), "the old name is an alias, not a file");
        assert!(names.contains(&"hell"));
        let sponza = entries.iter().find(|e| e.name == "sponza").unwrap();
        assert!(sponza.checkpoint("atrium").is_some());
        assert!(sponza.checkpoint("dark-corner").is_some());
        let bounce = entries.iter().find(|e| e.name == "bounce_corner").unwrap();
        assert_eq!(bounce.check.checkpoint, "room-a");
        assert!(bounce.checkpoint("corner").is_some());
        for entry in &entries {
            assert!(
                entry.checkpoint(&entry.check.checkpoint).is_some(),
                "{} check {}",
                entry.name,
                entry.check.checkpoint
            );
        }
    }
}

#[test]
fn terrain_sources_are_repeatable_and_require_a_terrain_scene() -> Result<(), String> {
    let base = "name valley\ncheckpoint hill 0 8 0 yaw 0\ncheck hill mean 5\n";
    let text = format!("{base}kind terrain\nterrain west.terrain\nterrain ../east.terrain\nterrain-inset road surface.terrain\nterrain-detail gravel.png\nterrain-stream-cells 10");
    let Kind::Terrain { sources, detail, scenery_cells, .. } = parse_str(&text)?.kind else {
        return Err("expected terrain".into());
    };
    assert_eq!(scenery_cells, Some(10));
    assert_eq!(sources[0].path, "west.terrain");
    assert_eq!(sources[1].path, "../east.terrain");
    assert_eq!(sources[0].insets, Vec::<String>::new());
    assert_eq!(sources[1].insets, ["road surface.terrain"]);
    assert_eq!(sources.len(), 2);
    assert_eq!(detail, Some(TerrainDetail { path: "gravel.png".into(), span_mm: 16 }));
    for invalid in [
        "kind terrain\nterrain-inset a\nterrain b",
        "kind terrain\nterrain a\nterrain-stream-cells 0",
        "kind terrain\nterrain a\nterrain-stream-cells 10\nterrain-stream-cells 12",
        "kind gltf\ngltf a\nterrain-stream-cells 10",
        "kind terrain\nterrain a\nterrain-vehicle missing {}",
        "kind terrain\nterrain a\nterrain-vehicle hill {}\nterrain-vehicle hill {}",
        "kind gltf\ngltf a\nterrain-vehicle hill {}",
        "kind gltf\ngltf a\nterrain-grass brush.json",
        "kind terrain\nterrain a\nterrain-grass a.json\nterrain-grass b.json",
        "kind terrain\nterrain a\nterrain-tree 0 1 2 -1",
        "kind terrain\nterrain a\nterrain-tree inf 0 1 2",
        "kind terrain\nterrain a\nterrain-tree 1 2 -3 4",
        "kind terrain\nterrain a\nterrain-wind 1 0 1 2 3",
        "kind terrain\nterrain a\nterrain-wind 1 0 0 0 1\nterrain-wind 0 1 0 0 1",
        "kind terrain", "kind terrain\nterrain", "kind gltf\ngltf a\nterrain b",
        "kind gltf\ngltf a\nterrain-spacing 2",
        "kind terrain\nterrain-level 3 3 0 a", "kind terrain\nterrain-level -5 3 NaN a",
    ] {
        assert!(parse_str(&format!("{base}{invalid}")).is_err());
    }
    for bad in ["0", "-1", "inf", "NaN", "2 3", "2\nterrain-spacing 2"] {
        assert!(parse_str(&format!("{text}\nterrain-spacing {bad}")).is_err());
    }
    Ok(())
}

#[test]
fn terrain_detail_accepts_one_span_after_a_path_with_spaces() -> Result<(), String> {
    let text = "name valley\ncheckpoint hill 0 8 0 yaw 0\ncheck hill mean 5\nkind terrain\nterrain west.terrain\nterrain-detail gravel stone.png";
    for span_mm in [1, 48, 1000] {
        let scene = format!("{text} span-mm={span_mm}");
        let Kind::Terrain { detail, .. } = parse_str(&scene)?.kind else {
            return Err("expected terrain".into());
        };
        assert_eq!(detail, Some(TerrainDetail { path: "gravel stone.png".into(), span_mm }));
    }
    for invalid in ["", "0", "-1", "1.5", "1001", "65536", "4 span-mm=5", "8 extra"] {
        assert!(parse_str(&format!("{text} span-mm={invalid}")).is_err());
    }
    Ok(())
}

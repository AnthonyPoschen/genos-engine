//! Automated high-to-low game mesh asset builder (`genos-mesh-build` and MCP `build_game_mesh`).
//!
//! Reads a source directory (such as `assets/source/<name>/`) containing
//! `master.gmesh` or `master.json` plus an optional `cage.gmesh` / `cage.json`,
//! ensures the low-poly cage has packed UVs, bakes tangent-space normal,
//! ambient occlusion, and curvature maps via [`crate::bake_maps`], bakes the
//! part materials into base colour, ORM, material ID and tint mask maps via
//! [`crate::material_bake`], and writes the game-ready mesh, PNG maps, the
//! material legend and `build_report.json` into the output directory (such
//! as `assets/built/<name>/`).

use std::path::{Path, PathBuf};
use std::time::Instant;

use genos_json::{bool as json_bool, encode, float, int, object, string, Value};
use genos_meshcheck::topology;

use crate::bake_maps::BakeOptions;
use crate::material_bake::{bake_material_maps, write_outputs, MaterialOptions, SlotReport};
use crate::multires::Level;
use crate::retopo::RetopoAsk;
use crate::surface::Projection;
use crate::{Limits, Mesh};

/// Output mesh serialization format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutputFormat {
    Gmesh,
    Json,
}

impl OutputFormat {
    /// Parse `"gmesh"` or `"json"`.
    ///
    /// # Errors
    /// Returns an error for any other format name.
    pub fn parse(text: &str) -> Result<Self, String> {
        match text {
            "gmesh" => Ok(Self::Gmesh),
            "json" => Ok(Self::Json),
            other => Err(format!("format must be gmesh or json, not {other:?}")),
        }
    }

    #[must_use]
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Gmesh => "gmesh",
            Self::Json => "json",
        }
    }
}

/// Input parameters for [`build_game_mesh`].
#[derive(Clone, Debug)]
pub struct BuildRequest {
    pub source_dir: PathBuf,
    pub out_dir: PathBuf,
    pub name: Option<String>,
    pub cage_path: Option<PathBuf>,
    pub bake: BakeOptions,
    pub target_faces: Option<u32>,
    pub format: OutputFormat,
    /// Where recipes are found, and the build-time parameter overrides.
    pub materials: MaterialOptions,
}

impl BuildRequest {
    #[must_use]
    pub fn new(source_dir: PathBuf, out_dir: PathBuf) -> Self {
        Self {
            source_dir,
            out_dir,
            name: None,
            cage_path: None,
            bake: BakeOptions {
                size: 1024,
                ..BakeOptions::default()
            },
            target_faces: None,
            format: OutputFormat::Gmesh,
            materials: MaterialOptions::default(),
        }
    }
}

/// Metrics and output file paths produced by [`build_game_mesh`].
#[derive(Clone, Debug)]
pub struct BuildReport {
    pub name: String,
    pub source_dir: String,
    pub master_path: String,
    pub cage_source: String,
    pub format: OutputFormat,
    pub mesh_path: String,
    pub mesh_bytes: usize,
    pub report_path: String,
    pub high_vertices: usize,
    pub high_faces: usize,
    pub low_vertices: usize,
    pub low_faces: usize,
    pub low_triangles: usize,
    pub low_manifold: bool,
    pub low_boundary_loops: usize,
    pub size: usize,
    pub texels_baked: usize,
    pub ray_misses: usize,
    pub max_distance_hit: f64,
    pub bake_elapsed_ms: u64,
    pub total_elapsed_ms: u64,
    pub normal_png: String,
    pub ao_png: String,
    pub curvature_png: String,
    pub miss_png: Option<String>,
    pub albedo_png: String,
    pub orm_png: String,
    pub material_id_png: String,
    pub tint_mask_png: String,
    pub materials_json: String,
    pub material_elapsed_ms: u64,
    pub materials: Vec<SlotReport>,
    /// The game mesh's draw order (`Mesh::draw_groups`): per region a slot
    /// option shows or hides, its runs of faces, so a hidden region is a
    /// skipped range at draw time.
    pub regions: std::collections::BTreeMap<String, Vec<[u32; 2]>>,
}

impl BuildReport {
    /// Serialize the report as deterministic JSON.
    #[must_use]
    pub fn to_json(&self) -> Value {
        let mut bake_fields = vec![
            ("size".to_owned(), size_val(self.size)),
            ("texels_baked".to_owned(), size_val(self.texels_baked)),
            ("ray_misses".to_owned(), size_val(self.ray_misses)),
            ("max_distance_hit".to_owned(), float(round6(self.max_distance_hit))),
            ("elapsed_ms".to_owned(), u64_val(self.bake_elapsed_ms)),
            ("normal_png".to_owned(), string(&self.normal_png)),
            ("ao_png".to_owned(), string(&self.ao_png)),
            ("curvature_png".to_owned(), string(&self.curvature_png)),
            ("albedo_png".to_owned(), string(&self.albedo_png)),
            ("orm_png".to_owned(), string(&self.orm_png)),
            ("material_id_png".to_owned(), string(&self.material_id_png)),
            ("tint_mask_png".to_owned(), string(&self.tint_mask_png)),
            ("materials_json".to_owned(), string(&self.materials_json)),
            ("material_elapsed_ms".to_owned(), u64_val(self.material_elapsed_ms)),
        ];
        if let Some(miss) = &self.miss_png {
            bake_fields.push(("miss_png".to_owned(), string(miss)));
        }

        object([
            ("name", string(&self.name)),
            ("source_dir", string(&self.source_dir)),
            ("master_path", string(&self.master_path)),
            ("cage_source", string(&self.cage_source)),
            ("format", string(self.format.extension())),
            ("mesh_path", string(&self.mesh_path)),
            ("mesh_bytes", size_val(self.mesh_bytes)),
            ("report_path", string(&self.report_path)),
            ("high_vertices", size_val(self.high_vertices)),
            ("high_faces", size_val(self.high_faces)),
            ("low_vertices", size_val(self.low_vertices)),
            ("low_faces", size_val(self.low_faces)),
            ("low_triangles", size_val(self.low_triangles)),
            ("low_manifold", json_bool(self.low_manifold)),
            ("low_boundary_loops", size_val(self.low_boundary_loops)),
            ("bake", Value::Object(bake_fields)),
            (
                "materials",
                genos_json::array(
                    self.materials
                        .iter()
                        .map(|m| {
                            object([
                                ("index", int(i64::from(m.index))),
                                ("name", string(&m.name)),
                                ("source", string(&m.source)),
                                ("texels", size_val(m.texels)),
                                ("mask_channel", m.mask_channel.map_or(Value::Null, |c| string(["r", "g", "b", "a"][c.min(3)]))),
                            ])
                        })
                        .collect(),
                ),
            ),
            (
                "regions",
                Value::Object(self.regions.iter().map(|(r, runs)| (r.clone(), genos_json::array(runs.iter().map(|[a, b]| genos_json::array(vec![int(i64::from(*a)), int(i64::from(*b))])).collect()))).collect()),
            ),
            ("total_elapsed_ms", u64_val(self.total_elapsed_ms)),
        ])
    }
}

/// Complete output of [`build_game_mesh`]: metrics report and built low-poly mesh.
#[derive(Clone, Debug)]
pub struct BuildOutput {
    pub report: BuildReport,
    pub low_mesh: Mesh,
}

/// Execute the automated high-to-low game mesh asset build.
///
/// # Errors
/// Returns an error if the source master is missing or invalid, UV unwrapping
/// or map baking fails, or outputs cannot be written.
pub fn build_game_mesh(req: &BuildRequest) -> Result<BuildOutput, String> {
    let total_start = Instant::now();
    if !req.source_dir.is_dir() {
        return Err(format!(
            "source directory does not exist: {}",
            req.source_dir.display()
        ));
    }

    let name = req
        .name
        .clone()
        .filter(|s| !s.is_empty())
        .or_else(|| {
            req.source_dir
                .file_name()
                .and_then(|s| s.to_str())
                .map(str::to_owned)
        })
        .unwrap_or_else(|| "asset".to_owned());

    let master_path = resolve_master(&req.source_dir, &name)?;
    let master = Mesh::load_file(&master_path)?;

    let (high, mut low, cage_source) = resolve_high_and_low(req, &master)?;
    ensure_uvs(&mut low)?;

    let (baked, material_maps) = bake_material_maps(&low, &high, &req.bake, &req.materials)?;

    std::fs::create_dir_all(&req.out_dir).map_err(|e| {
        format!(
            "could not create output directory {}: {e}",
            req.out_dir.display()
        )
    })?;

    let normal_path = req.out_dir.join(format!("{name}_normal.png"));
    let ao_path = req.out_dir.join(format!("{name}_ao.png"));
    let curv_path = req.out_dir.join(format!("{name}_curvature.png"));
    write_png(&normal_path, &baked.normal_rgb, baked.size)?;
    write_png(&ao_path, &baked.ao_rgb, baked.size)?;
    write_png(&curv_path, &baked.curvature_rgb, baked.size)?;

    let miss_png = if let Some(miss_rgb) = &baked.miss_rgb {
        let miss_path = req.out_dir.join(format!("{name}_miss.png"));
        write_png(&miss_path, miss_rgb, baked.size)?;
        Some(miss_path.display().to_string())
    } else {
        None
    };

    let material_files = write_outputs(&req.out_dir, &name, &material_maps)?;

    let mesh_path = req
        .out_dir
        .join(format!("{name}.{}", req.format.extension()));
    let mesh_bytes = low.save_file(&mesh_path)?;

    let topo = topology::check(&low.model);
    let low_manifold = topo.non_manifold_edges.is_empty();
    let report_path = req.out_dir.join("build_report.json");
    let total_elapsed_ms = u64::try_from(total_start.elapsed().as_millis()).unwrap_or(u64::MAX);

    let report = BuildReport {
        name,
        source_dir: req.source_dir.display().to_string(),
        master_path: master_path.display().to_string(),
        cage_source,
        format: req.format,
        mesh_path: mesh_path.display().to_string(),
        mesh_bytes,
        report_path: report_path.display().to_string(),
        high_vertices: high.model.vertices.len(),
        high_faces: high.model.faces.len(),
        low_vertices: low.model.vertices.len(),
        low_faces: low.model.faces.len(),
        low_triangles: topo.triangles,
        low_manifold,
        low_boundary_loops: topo.boundary_loops,
        regions: low.draw_groups().regions,
        size: baked.size,
        texels_baked: baked.texels_baked,
        ray_misses: baked.ray_misses,
        max_distance_hit: baked.max_distance_hit,
        bake_elapsed_ms: baked.elapsed_ms,
        total_elapsed_ms,
        normal_png: normal_path.display().to_string(),
        ao_png: ao_path.display().to_string(),
        curvature_png: curv_path.display().to_string(),
        miss_png,
        albedo_png: material_files.albedo.display().to_string(),
        orm_png: material_files.orm.display().to_string(),
        material_id_png: material_files.material_id.display().to_string(),
        tint_mask_png: material_files.tint_mask.display().to_string(),
        materials_json: material_files.legend.display().to_string(),
        material_elapsed_ms: material_maps.elapsed_ms,
        materials: material_maps.slots,
    };

    let report_json = encode(&report.to_json());
    std::fs::write(&report_path, report_json)
        .map_err(|e| format!("could not write {}: {e}", report_path.display()))?;

    Ok(BuildOutput {
        report,
        low_mesh: low,
    })
}

fn resolve_master(source_dir: &Path, name: &str) -> Result<PathBuf, String> {
    let candidates = [
        source_dir.join("master.gmesh"),
        source_dir.join("master.json"),
        source_dir.join(format!("{name}.gmesh")),
        source_dir.join(format!("{name}.json")),
    ];
    for candidate in &candidates {
        if candidate.is_file() {
            return Ok(candidate.clone());
        }
    }
    Err(format!(
        "no master.gmesh or master.json found in {}",
        source_dir.display()
    ))
}

fn resolve_high_and_low(req: &BuildRequest, master: &Mesh) -> Result<(Mesh, Mesh, String), String> {
    if let Some(explicit) = &req.cage_path {
        let low = Mesh::load_file(explicit)?;
        return Ok((master.clone(), low, format!("explicit:{}", explicit.display())));
    }

    for candidate in [req.source_dir.join("cage.gmesh"), req.source_dir.join("cage.json")] {
        if candidate.is_file() {
            let low = Mesh::load_file(&candidate)?;
            return Ok((master.clone(), low, format!("file:{}", candidate.display())));
        }
    }

    if master.multires.is_some() {
        let mut high = master.clone();
        let _ = high.multires_level(Level::High);
        let mut low = master.clone();
        let _ = low.multires_level(Level::Low);
        low.multires = None;
        high.multires = None;
        return Ok((high, low, "multires".to_owned()));
    }

    let high_faces = master.model.faces.len();
    let want_retopo = req.target_faces.is_some() || high_faces > 256;
    if want_retopo {
        let target = req.target_faces.unwrap_or_else(|| {
            u32::try_from((high_faces / 4).clamp(64, 4000)).unwrap_or(1000)
        });
        let ask = RetopoAsk {
            target_faces: Some(target),
            ..RetopoAsk::default()
        };
        if let Ok(done) = master.retopo(&ask) {
            if !done.mesh.model.faces.is_empty() {
                return Ok((master.clone(), done.mesh, "retopo".to_owned()));
            }
        }
    }

    Ok((master.clone(), master.clone(), "copy".to_owned()))
}

fn ensure_uvs(mesh: &mut Mesh) -> Result<(), String> {
    if !mesh.model.faces.is_empty() && mesh.model.uvs.len() >= mesh.model.faces.len() {
        return Ok(());
    }
    if mesh.unwrap_uvs_within(&[], Limits::default()).is_ok() && mesh.pack_uvs(0.004).is_ok() {
        return Ok(());
    }
    mesh.project_uvs(&[], Projection::Box, 1.0)?;
    let _ = mesh.pack_uvs(0.004);
    Ok(())
}

/// Write an RGB image (`size` x `size`) as a PNG.
///
/// # Errors
/// The file cannot be written.
pub fn write_png(path: &Path, rgb: &[u8], size: usize) -> Result<(), String> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("could not make {}: {e}", dir.display()))?;
    }
    let bytes = crate::raster::png(rgb, size, size);
    std::fs::write(path, bytes).map_err(|e| format!("could not write {}: {e}", path.display()))
}

fn size_val(n: usize) -> Value {
    int(i64::try_from(n).unwrap_or(i64::MAX))
}

fn u64_val(n: u64) -> Value {
    int(i64::try_from(n).unwrap_or(i64::MAX))
}

fn round6(v: f64) -> f64 {
    (v * 1.0e6).round() / 1.0e6
}

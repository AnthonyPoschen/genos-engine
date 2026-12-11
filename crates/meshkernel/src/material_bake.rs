//! The material pass of the mesh build: part materials to baked PBR maps.
//!
//! The high-to-low bake ([`crate::bake_maps`]) casts one ray per texel. With
//! part materials it also records the material index of the face each ray
//! hits and the point it hit. This module turns those, the material recipes
//! (`genos_assets::recipe`), the baked AO and the turning of the high
//! surface near each point ([`crate::edge_field`]) into a base colour map, a
//! packed ORM map (R occlusion, G roughness, B metallic), a material ID map
//! and an RGBA tint mask. A texel shows one material; padding copies
//! the nearest covered texel and never blends two materials. The record is
//! `docs/systems/material-recipes.md`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

use std::sync::OnceLock;

use genos_assets::recipe::{Camo, CamoLayer, CamoShape, MaterialRef, ParamValue, Pattern, Recipe, Values};
use genos_json::{array, bool as json_bool, int, object, string, Value};

use crate::bake_maps::{bake_internal, floor_clamped, to_u8, usize_to_f64, BakeOptions, BakeResult, FaceMaterials, LowSample, NO_MATERIAL};
use crate::edge_field::EdgeField;
use crate::vec3::V3;
use crate::Mesh;

/// Most tintable materials one tint mask holds (its R, G, B and A channels).
pub const MASK_CHANNELS: usize = 4;
/// The size of an edge wear chip, in metres.
pub(crate) const CHIP_M: f64 = 0.006;
/// The size of a dirt and roughness blotch, in metres.
pub(crate) const MOTTLE_M: f64 = 0.02;
/// The wear ball radius at wear 0 and the growth to wear 1, in metres: wear
/// `w` reads the surface's turning in a ball of `WEAR_REACH_M + w * WEAR_GROW_M`.
pub(crate) const WEAR_REACH_M: f64 = 0.0005;
pub(crate) const WEAR_GROW_M: f64 = 0.0055;
/// How many times wider the ball is that tells an edge from an even curve.
pub(crate) const WEAR_WIDE: f64 = 3.0;
/// The least wear ball radius, in texels, so a coarse bake still draws an edge.
pub(crate) const WEAR_REACH_TEXELS: f64 = 2.0;
/// The convex turning (radians) inside the wear ball where bare edge starts,
/// at wear 0, and how much wear 1 lowers it. A sharp 90 degree edge turns
/// pi / 2: at the default wear only the chips where the noise is high pass;
/// at wear 1 the whole edge and its bevel do. One 22.5 degree facet of a
/// cylinder stays under it.
pub(crate) const WEAR_TURN: f64 = 1.6;
pub(crate) const WEAR_TURN_DROP: f64 = 1.1;
/// The ball radius dirt reads concave turning in, metres.
pub(crate) const DIRT_REACH_M: f64 = 0.006;
/// The patch size of the face wear that wear over 0.5 adds, metres.
pub(crate) const FACE_WEAR_M: f64 = 0.025;
/// Dirt at or over this share clears metallic: dirt is a dielectric film.
const DIRT_CLEARS_METAL: f64 = 0.5;
/// The pattern's height, as a share of its period, at relief 1. A sine
/// pattern then tilts the normal by a slope of about 0.6.
const RELIEF_HEIGHT: f64 = 0.1;
/// How fast the three planar projections hand over on a curve: the weight of
/// a projection is its normal component to this power.
const TRIPLANAR_POWER: i32 = 8;

/// Where the build finds recipes, and the build-time parameter overrides.
#[derive(Clone, Debug)]
pub struct MaterialOptions {
    /// The project root that recipe paths start from.
    pub root: PathBuf,
    /// The folder, from `root`, a material name is looked up in.
    pub materials_dir: String,
    /// `(material, parameter, value)`: a material by its legend name.
    pub params: Vec<(String, String, ParamValue)>,
    /// Also bake the finish layers ([`FinishLayers`]): the maps with no wear
    /// and no dirt, and per texel the wear at which it turns bare and its
    /// dirt cavity, so a runtime `wear` and `dirt` value can be composed
    /// without a new bake (`crate::finish`).
    pub finish_layers: bool,
}

impl Default for MaterialOptions {
    fn default() -> Self {
        Self { root: PathBuf::from("."), materials_dir: "assets/materials".to_owned(), params: Vec::new(), finish_layers: false }
    }
}

impl MaterialOptions {
    /// Read one `--param` text: `<material>.<parameter>=<value>`.
    ///
    /// # Errors
    /// The text has no `.` or `=`, or the value is not one or three numbers.
    pub fn parse_param(text: &str) -> Result<(String, String, ParamValue), String> {
        let (name, value) = text.split_once('=').ok_or_else(|| format!("{text:?} is <material>.<parameter>=<value>"))?;
        let (material, param) = name.split_once('.').ok_or_else(|| format!("{text:?} is <material>.<parameter>=<value>"))?;
        Ok((material.trim().to_owned(), param.trim().to_owned(), ParamValue::parse_text(value)?))
    }
}

/// Where a material slot's recipe came from.
#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    /// Faces of no material part and no coloured part: neutral grey.
    Default,
    /// Faces of a coloured part with no material.
    PartColor([f64; 3]),
    /// A part material and the recipe file it found.
    Recipe { material: MaterialRef, path: String },
}

impl Source {
    fn label(&self) -> String {
        match self {
            Source::Default => "default".to_owned(),
            Source::PartColor(c) => format!("color_{:02x}{:02x}{:02x}", to_u8(c[0] * 255.0), to_u8(c[1] * 255.0), to_u8(c[2] * 255.0)),
            Source::Recipe { path, .. } => path.clone(),
        }
    }
}

/// One material of the bake.
#[derive(Clone, Debug)]
pub struct MaterialSlot {
    pub name: String,
    pub source: Source,
    pub recipe: Recipe,
    pub values: Values,
}

impl MaterialSlot {
    /// The recipe's pattern or its detail tilts the normal map.
    #[must_use]
    pub fn has_relief(&self) -> bool {
        self.values.relief > 0.0 || self.recipe.detail.is_some_and(|d| d.relief > 0.0) || self.recipe.features.iter().any(|d| d.relief > 0.0)
    }
}

/// One row of the legend.
#[derive(Clone, Debug, PartialEq)]
pub struct SlotReport {
    pub index: u16,
    pub name: String,
    pub source: String,
    pub id_color: [u8; 3],
    /// The tint mask channel (0 R, 1 G, 2 B, 3 A), when the recipe is tintable and a channel was free.
    pub mask_channel: Option<usize>,
    /// Covered texels (before padding) that show this material.
    pub texels: usize,
    pub metallic: f64,
    pub values: Values,
    /// What wear and dirt turn the material into, for the finish layers.
    pub finish: crate::finish::FinishMaterial,
}

/// The finish layers of one bake (`--finish-layers`), each `size * size` texels.
#[derive(Clone, Debug)]
pub struct FinishLayers {
    /// sRGB base colour with no wear and no dirt, 3 bytes a texel.
    pub albedo_rgb: Vec<u8>,
    /// ORM with no wear and no dirt, 3 bytes a texel.
    pub orm_rgb: Vec<u8>,
    /// 4 bytes a texel: R the wear at which the texel turns bare (0 to 254
    /// for 0 to 1, 255 never), G the dirt cavity (0 to 1), B the material
    /// index, A 255 where a texel is covered.
    pub finish_rgba: Vec<u8>,
}

/// The material maps of one bake, each `size * size` texels.
#[derive(Clone, Debug)]
pub struct MaterialMaps {
    pub size: usize,
    /// sRGB base colour, 3 bytes a texel.
    pub albedo_rgb: Vec<u8>,
    /// R occlusion, G roughness, B metallic (linear), 3 bytes a texel.
    pub orm_rgb: Vec<u8>,
    /// One flat colour per material, 3 bytes a texel.
    pub id_rgb: Vec<u8>,
    /// One channel per tintable material, 4 bytes a texel.
    pub tint_rgba: Vec<u8>,
    /// The material index of each texel after padding ([`NO_MATERIAL`] where nothing reached).
    pub ids: Vec<u16>,
    pub slots: Vec<SlotReport>,
    pub elapsed_ms: u64,
    /// The finish layers, when [`MaterialOptions::finish_layers`] asked for them.
    pub finish: Option<FinishLayers>,
}

impl MaterialMaps {
    /// The legend `<name>_materials.json` holds.
    #[must_use]
    pub fn legend(&self) -> Value {
        let rows = self.slots.iter().map(|s| {
            object([
                ("index", int(i64::from(s.index))),
                ("name", string(s.name.clone())),
                ("source", string(s.source.clone())),
                ("id_color", array(s.id_color.iter().map(|c| int(i64::from(*c))).collect())),
                ("mask_channel", s.mask_channel.map_or(Value::Null, |c| string(["r", "g", "b", "a"][c.min(3)]))),
                ("texels", int(i64::try_from(s.texels).unwrap_or(i64::MAX))),
                ("metallic", genos_json::float(s.metallic)),
                ("tintable", json_bool(s.mask_channel.is_some())),
                ("params", s.values.to_json()),
                ("finish", s.finish.to_json()),
            ])
        });
        object([("format", string("genos-material-legend")), ("size", int(i64::try_from(self.size).unwrap_or(i64::MAX))), ("materials", array(rows.collect()))])
    }
}

/// The materials, the high mesh's face indices, and the low mesh's face indices.
pub type Resolved = (Vec<MaterialSlot>, BTreeMap<u64, u16>, BTreeMap<u64, u16>);

/// The materials of `low` and `high`, and each face's material index. Index 0
/// is always the default grey. The high map holds only faces of a material
/// part; the low map holds every face, so a texel whose high face has no
/// material takes its low face's.
///
/// # Errors
/// A recipe file is missing or does not parse (the error names the part and
/// the path), or a parameter override names no material or is out of range.
pub fn resolve_slots(low: &Mesh, high: &Mesh, opts: &MaterialOptions) -> Result<Resolved, String> {
    let mut slots: Vec<MaterialSlot> = vec![plain_slot("default".to_owned(), Source::Default, [0.5; 3])];
    let mut by_ref: BTreeMap<MaterialRef, u16> = BTreeMap::new();
    let mut by_color: BTreeMap<[u64; 3], u16> = BTreeMap::new();
    let mut add_ref = |mesh: &Mesh, material: &MaterialRef, slots: &mut Vec<MaterialSlot>| -> Result<u16, String> {
        if let Some(&i) = by_ref.get(material) {
            return Ok(i);
        }
        let path = material.path(&opts.materials_dir);
        let part = mesh.parts.values().find(|p| p.material.as_ref() == Some(material)).map_or("?", |p| p.name.as_str());
        let file = opts.root.join(&path);
        let text = std::fs::read_to_string(&file).map_err(|e| format!("part {part}: material {}: {path}: {e}", material.label()))?;
        if text.starts_with(genos_assets::registry::LFS_POINTER) {
            return Err(format!("part {part}: material {}: {path} is a Git LFS pointer; run git lfs pull", material.label()));
        }
        let recipe = Recipe::parse(&text).map_err(|e| format!("part {part}: material {}: {path}: {e}", material.label()))?;
        let values = recipe.values(&[]).map_err(|e| format!("{path}: {e}"))?;
        let index = next_index(slots.len())?;
        slots.push(MaterialSlot { name: unique_name(slots, &material.label()), source: Source::Recipe { material: material.clone(), path }, recipe, values });
        by_ref.insert(material.clone(), index);
        Ok(index)
    };
    let mut high_map = BTreeMap::new();
    for (face, material) in high.face_materials() {
        high_map.insert(face, add_ref(high, &material, &mut slots)?);
    }
    let mut low_map = BTreeMap::new();
    let low_materials = low.face_materials();
    let low_colors = low.face_colors();
    for &face in low.model.faces.keys() {
        let index = if let Some(material) = low_materials.get(&face) {
            add_ref(low, material, &mut slots)?
        } else if let Some(color) = low_colors.get(&face) {
            let key = color.map(f64::to_bits);
            if let Some(&i) = by_color.get(&key) {
                i
            } else {
                let index = next_index(slots.len())?;
                let source = Source::PartColor(*color);
                slots.push(plain_slot(source.label(), source, *color));
                by_color.insert(key, index);
                index
            }
        } else {
            0
        };
        low_map.insert(face, index);
    }
    for (material, param, value) in &opts.params {
        let names: Vec<String> = slots.iter().map(|s| s.name.clone()).collect();
        let slot = slots
            .iter_mut()
            .find(|s| &s.name == material)
            .ok_or_else(|| format!("--param {material}.{param}: no material is named {material}; the materials are {}", names.join(", ")))?;
        let merged = merge(&slot.recipe, &slot.values, &[(param.clone(), *value)]).map_err(|e| format!("--param {material}.{e}"))?;
        slot.values = merged;
    }
    Ok((slots, high_map, low_map))
}

fn merge(recipe: &Recipe, current: &Values, overrides: &[(String, ParamValue)]) -> Result<Values, String> {
    let fresh = recipe.values(overrides)?;
    let mut out = *current;
    for (name, _) in overrides {
        match name.as_str() {
            "tint" => out.tint = fresh.tint,
            "wear" => out.wear = fresh.wear,
            "dirt" => out.dirt = fresh.dirt,
            "roughness_variation" => out.roughness_variation = fresh.roughness_variation,
            "pattern_scale" => out.pattern_scale = fresh.pattern_scale,
            "relief" => out.relief = fresh.relief,
            _ => out.pattern_strength = fresh.pattern_strength,
        }
    }
    Ok(out)
}

fn next_index(len: usize) -> Result<u16, String> {
    u16::try_from(len).ok().filter(|i| *i < NO_MATERIAL).ok_or_else(|| "a mesh has at most 65534 materials".to_owned())
}

fn unique_name(slots: &[MaterialSlot], label: &str) -> String {
    let mut name = label.to_owned();
    let mut n = 2;
    while slots.iter().any(|s| s.name == name) {
        name = format!("{label}_{n}");
        n += 1;
    }
    name
}

fn plain_slot(name: String, source: Source, color: [f64; 3]) -> MaterialSlot {
    let recipe = Recipe::plain(color, 0.5, 0.0);
    // A plain slot is the flat colour: no wear, dirt or pattern.
    let values = Values { tint: [1.0; 3], wear: 0.0, dirt: 0.0, roughness_variation: 0.0, pattern_scale: Pattern::None.default_scale(), pattern_strength: 0.0, relief: 0.0 };
    MaterialSlot { name, source, recipe, values }
}

/// Bake the normal, AO and curvature maps and the material maps of `low`
/// from `high`.
///
/// # Errors
/// See [`resolve_slots`] and [`crate::bake_maps::bake_maps`].
pub fn bake_material_maps(low: &Mesh, high: &Mesh, bake: &BakeOptions, opts: &MaterialOptions) -> Result<(BakeResult, MaterialMaps), String> {
    let (slots, high_map, low_map) = resolve_slots(low, high, opts)?;
    bake_slots(low, high, bake, &slots, &high_map, &low_map, opts.finish_layers)
}

/// [`bake_material_maps`] with materials already resolved.
///
/// # Errors
/// See [`crate::bake_maps::bake_maps`].
pub fn bake_with_slots(low: &Mesh, high: &Mesh, bake: &BakeOptions, slots: &[MaterialSlot], high_map: &BTreeMap<u64, u16>, low_map: &BTreeMap<u64, u16>) -> Result<(BakeResult, MaterialMaps), String> {
    bake_slots(low, high, bake, slots, high_map, low_map, false)
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn bake_slots(low: &Mesh, high: &Mesh, bake: &BakeOptions, slots: &[MaterialSlot], high_map: &BTreeMap<u64, u16>, low_map: &BTreeMap<u64, u16>, finish_layers: bool) -> Result<(BakeResult, MaterialMaps), String> {
    let mut baked = bake_internal(low, high, bake, Some(FaceMaterials { high: high_map, low: low_map }))?;
    let start = Instant::now();
    let size = baked.result.size;
    let texels = size * size;
    let channels = mask_channels(slots);

    let mut albedo_rgb = vec![0_u8; texels * 3];
    let mut orm_rgb = vec![0_u8; texels * 3];
    let mut tint_rgba = vec![0_u8; texels * 4];
    let worn = finish_layers || slots.iter().any(|s| s.values.wear > 0.0 || s.values.dirt > 0.0);
    let field = if worn { EdgeField::build(high, WEAR_REACH_M + WEAR_GROW_M) } else { EdgeField::build(&Mesh::new(), 1.0) };
    // A material with no wear (a marking, a lens, skin) adds no edges to the
    // wear of the surface round it: stamped letters wore a bright halo into
    // the receiver. Dirt still reads every edge, so letters collect grime.
    let unworn = |face: u64| high_map.get(&face).and_then(|i| slots.get(usize::from(*i))).is_some_and(|s| s.values.wear <= 0.0);
    let skip_any = worn && high.model.faces.keys().any(|f| unworn(*f));
    let wear_edges = if skip_any { Some(EdgeField::build_filtered(high, WEAR_REACH_M + WEAR_GROW_M, |f| !unworn(f))) } else { None };
    let wear = wear_fields(&baked.samples, &baked.ids, &baked.hits, &baked.result, slots, wear_edges.as_ref().unwrap_or(&field));
    let mut normal_rgb = std::mem::take(&mut baked.result.normal_rgb);
    let input = ShadeInput { samples: &baked.samples, ids: &baked.ids, hits: &baked.hits, baked: &baked.result, field: &field, wear: &wear };
    shade_parallel(&input, slots, &channels, Outputs { albedo: &mut albedo_rgb, orm: &mut orm_rgb, tint: &mut tint_rgba, normal: &mut normal_rgb });
    let mut finish = if finish_layers {
        // The clean maps: the same texels shaded with no wear and no dirt.
        let clean_slots: Vec<MaterialSlot> = slots
            .iter()
            .cloned()
            .map(|mut s| {
                s.values.wear = 0.0;
                s.values.dirt = 0.0;
                s
            })
            .collect();
        let (mut clean_albedo, mut clean_orm) = (vec![0_u8; texels * 3], vec![0_u8; texels * 3]);
        let (mut scratch_tint, mut scratch_normal) = (vec![0_u8; texels * 4], normal_rgb.clone());
        shade_parallel(&input, &clean_slots, &channels, Outputs { albedo: &mut clean_albedo, orm: &mut clean_orm, tint: &mut scratch_tint, normal: &mut scratch_normal });
        let field_of_wear = wear_edges.as_ref().unwrap_or(&field);
        let finish_rgba = crate::finish_bake::finish_map(&baked.samples, &baked.ids, &baked.hits, &baked.result, slots, field_of_wear, &field);
        Some(FinishLayers { albedo_rgb: clean_albedo, orm_rgb: clean_orm, finish_rgba })
    } else {
        None
    };

    let mut counts = vec![0_usize; slots.len()];
    for (sample, id) in baked.samples.iter().zip(&baked.ids) {
        if sample.is_some() {
            if let Some(c) = counts.get_mut(usize::from(*id)) {
                *c += 1;
            }
        }
    }
    let palette: Vec<[u8; 3]> = (0..slots.len()).map(id_color).collect();

    // Padding: each uncovered texel near an island copies one covered texel.
    let source = pad_sources(size, &baked.result.filled, bake.padding);
    let mut ids = baked.ids;
    copy_from(&source, &mut ids, 1);
    copy_from(&source, &mut albedo_rgb, 3);
    copy_from(&source, &mut orm_rgb, 3);
    copy_from(&source, &mut tint_rgba, 4);
    if let Some(f) = finish.as_mut() {
        copy_from(&source, &mut f.albedo_rgb, 3);
        copy_from(&source, &mut f.orm_rgb, 3);
        copy_from(&source, &mut f.finish_rgba, 4);
    }
    if slots.iter().any(MaterialSlot::has_relief) {
        copy_from(&source, &mut normal_rgb, 3);
    }
    baked.result.normal_rgb = normal_rgb;
    let mut id_rgb = vec![0_u8; texels * 3];
    for (px, id) in id_rgb.as_chunks_mut::<3>().0.iter_mut().zip(&ids) {
        if let Some(c) = palette.get(usize::from(*id)) {
            *px = *c;
        }
    }
    if ids.iter().all(|i| *i == NO_MATERIAL) {
        // A bake that covered nothing still ships a full set: neutral defaults.
        fill_neutral(&mut albedo_rgb, &mut orm_rgb);
    }

    let reports = slots
        .iter()
        .enumerate()
        .map(|(i, s)| SlotReport {
            index: u16::try_from(i).unwrap_or(NO_MATERIAL),
            name: s.name.clone(),
            source: s.source.label(),
            id_color: palette[i],
            mask_channel: channels.get(i).copied().flatten(),
            texels: counts[i],
            metallic: s.recipe.metallic,
            values: s.values,
            finish: finish_material(s),
        })
        .collect();
    let elapsed_ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
    Ok((baked.result, MaterialMaps { size, albedo_rgb, orm_rgb, id_rgb, tint_rgba, ids, slots: reports, elapsed_ms, finish }))
}

/// What wear and dirt do to a slot's material: its recipe's bare and dirt
/// values, and whether the recipe wears or gets dirty at all (its default is
/// over 0: markings, lenses and skin stay clean under a weapon's finish).
fn finish_material(slot: &MaterialSlot) -> crate::finish::FinishMaterial {
    let r = &slot.recipe;
    let defaults = r.values(&[]).unwrap_or(slot.values);
    crate::finish::FinishMaterial {
        wears: defaults.wear > 0.0,
        dirties: defaults.dirt > 0.0,
        wear_color: r.wear_color,
        wear_roughness: r.wear_roughness,
        wear_metallic: r.wear_metallic,
        dirt_color: r.dirt_color,
    }
}

fn fill_neutral(albedo: &mut [u8], orm: &mut [u8]) {
    for px in albedo.as_chunks_mut::<3>().0 {
        *px = [188, 188, 188];
    }
    for px in orm.as_chunks_mut::<3>().0 {
        *px = [255, 128, 0];
    }
}

/// The tint mask channel of each slot: the first four tintable recipes, in index order.
fn mask_channels(slots: &[MaterialSlot]) -> Vec<Option<usize>> {
    let mut next = 0;
    slots
        .iter()
        .map(|s| {
            if s.recipe.tintable && next < MASK_CHANNELS {
                next += 1;
                Some(next - 1)
            } else {
                None
            }
        })
        .collect()
}

/// A distinct flat colour per index; index 0 (default) is mid grey.
fn id_color(index: usize) -> [u8; 3] {
    if index == 0 {
        return [128, 128, 128];
    }
    let hue = (usize_to_f64(index) * 0.618_033_988_749_895).fract();
    let value = if index.is_multiple_of(2) { 0.75 } else { 0.95 };
    let rgb = hsv(hue, 0.7, value);
    rgb.map(|c| to_u8(c * 255.0))
}

fn hsv(h: f64, s: f64, v: f64) -> [f64; 3] {
    let f = |n: f64| {
        let k = (n + h * 6.0) % 6.0;
        v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)
    };
    [f(5.0), f(3.0), f(1.0)]
}

/// For each texel, the covered texel it shows: itself when covered, else the
/// first covered neighbour reached within `passes` rings, in a fixed order.
fn pad_sources(size: usize, filled: &[bool], passes: usize) -> Vec<Option<usize>> {
    let mut source: Vec<Option<usize>> = filled.iter().enumerate().map(|(i, f)| f.then_some(i)).collect();
    for _ in 0..passes {
        let before = source.clone();
        let mut changed = false;
        for y in 0..size {
            for x in 0..size {
                let idx = y * size + x;
                if before[idx].is_some() {
                    continue;
                }
                let mut found = None;
                'search: for ny in y.saturating_sub(1)..=(y + 1).min(size - 1) {
                    for nx in x.saturating_sub(1)..=(x + 1).min(size - 1) {
                        if let Some(s) = before[ny * size + nx] {
                            found = Some(s);
                            break 'search;
                        }
                    }
                }
                if found.is_some() {
                    source[idx] = found;
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
    source
}

fn copy_from<T: Copy>(source: &[Option<usize>], buffer: &mut [T], channels: usize) {
    for (idx, from) in source.iter().enumerate() {
        if let Some(from) = from.filter(|f| *f != idx) {
            let (a, b) = (from * channels, idx * channels);
            for c in 0..channels {
                buffer[b + c] = buffer[a + c];
            }
        }
    }
}

/// What the shading pass reads, one entry a texel.
struct ShadeInput<'a> {
    samples: &'a [Option<LowSample>],
    ids: &'a [u16],
    hits: &'a [V3],
    baked: &'a BakeResult,
    field: &'a EdgeField,
    /// The wear field of each texel ([`wear_fields`]).
    wear: &'a [f64],
}

/// The maps the shading pass writes.
struct Outputs<'a> {
    albedo: &'a mut [u8],
    orm: &'a mut [u8],
    tint: &'a mut [u8],
    /// The baked tangent-space normal; a material with relief tilts it.
    normal: &'a mut [u8],
}

fn shade_parallel(input: &ShadeInput<'_>, slots: &[MaterialSlot], channels: &[Option<usize>], out: Outputs<'_>) {
    let Outputs { albedo, orm, tint, normal } = out;
    let texels = input.samples.len();
    let threads = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get).clamp(1, 8);
    let per = texels.div_ceil(threads).max(1);
    std::thread::scope(|scope| {
        let parts = input.samples.chunks(per).zip(input.ids.chunks(per)).zip(albedo.chunks_mut(per * 3)).zip(orm.chunks_mut(per * 3)).zip(tint.chunks_mut(per * 4)).zip(normal.chunks_mut(per * 3)).enumerate();
        for (chunk, (((((s, i), a), o), t), n)) in parts {
            let first = chunk * per;
            scope.spawn(move || {
                for (k, sample) in s.iter().enumerate() {
                    let Some(sample) = sample else {
                        continue;
                    };
                    let Some(slot) = slots.get(usize::from(i[k])) else {
                        continue;
                    };
                    let at = first + k;
                    let ao = f64::from(input.baked.ao_rgb[at * 3]) / 255.0;
                    let hit = input.hits.get(at).copied().unwrap_or(sample.pos);
                    let worn = wear_mask(input.wear, input.ids, input.baked.size, at);
                    let texel = shade_texel(slot, usize::from(i[k]), sample, hit, ao, worn, input.field);
                    a[k * 3..k * 3 + 3].copy_from_slice(&texel.albedo.map(|c| to_u8(srgb(c) * 255.0)));
                    o[k * 3..k * 3 + 3].copy_from_slice(&[to_u8(ao * 255.0), to_u8(texel.roughness * 255.0), to_u8(texel.metallic * 255.0)]);
                    if let Some(channel) = channels.get(usize::from(i[k])).copied().flatten() {
                        t[k * 4 + channel] = to_u8(texel.mask * 255.0);
                    }
                    if texel.slope != [0.0, 0.0] {
                        if let Some(px) = n.get_mut(k * 3..k * 3 + 3) {
                            tilt_normal(px, texel.slope);
                        }
                    }
                }
            });
        }
    });
}

/// One shaded texel, linear.
#[derive(Clone, Copy, Debug)]
struct Texel {
    albedo: [f64; 3],
    roughness: f64,
    metallic: f64,
    /// The share the runtime tint applies to: 1 on the clean material, 0 under wear.
    mask: f64,
    /// The pattern's height change per unit length along the texel's tangent and bitangent.
    slope: [f64; 2],
}

/// Tilt one encoded tangent-space normal by a height slope (a whiteout blend:
/// the detail normal `(-sx, -sy, 1)` added to the baked one in its plane).
fn tilt_normal(px: &mut [u8], slope: [f64; 2]) {
    let decode = |b: u8| f64::from(b) / 255.0 * 2.0 - 1.0;
    let n = [decode(px[0]) - slope[0], decode(px[1]) - slope[1], decode(px[2]).max(1.0e-3)];
    let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    for (b, c) in px.iter_mut().zip(n) {
        *b = to_u8((c / len * 0.5 + 0.5) * 255.0);
    }
}

/// A material's noise position: the point, moved by a per-material offset.
pub(crate) fn seeded(index: usize, p: V3) -> V3 {
    let seed = usize_to_f64(index) * 17.31;
    [p[0] + seed, p[1] + seed * 0.5, p[2] - seed]
}

/// The wear field at `p`: above 0 is bare, below 0 is the clean coat. It is
/// the convex turning near `p` (edges only: a flat face has none), broken up
/// by chip noise and less where AO is low. Over wear 0.5, noise patches on
/// the open faces join it.
pub(crate) fn wear_field(index: usize, wear: f64, p: V3, ao: f64, texel: f64, field: &EdgeField) -> f64 {
    let at = seeded(index, p);
    let reach = (WEAR_REACH_M + WEAR_GROW_M * wear).max(WEAR_REACH_TEXELS * texel);
    // An edge is turning that is local: what the ball holds over a third of
    // what a ball three times as wide holds. A cylinder or a gentle curve
    // turns evenly, so the two balls hold the same share and it does not
    // wear as a whole; a sharp edge keeps its full turn at the centre.
    let near = field.turning(p, reach).convex;
    let wide = field.turning(p, reach * WEAR_WIDE).convex;
    let convex = (near - wide / WEAR_WIDE).max(0.0) * WEAR_WIDE / (WEAR_WIDE - 1.0);
    let chip = 0.5 * noise3(scale3(at, 1.0 / CHIP_M)) + 0.3 * noise3(scale3(at, 2.5 / CHIP_M)) + 0.2 * noise3(scale3(at, 0.4 / CHIP_M));
    let exposure = 0.7 + 0.3 * ao;
    let edge = convex * exposure * (1.0 + 0.8 * chip) - (WEAR_TURN - WEAR_TURN_DROP * wear);
    let face_amount = ((wear - 0.5) / 0.5).clamp(0.0, 1.0);
    if face_amount <= 0.0 {
        return edge;
    }
    let noise = 0.7 * noise3(scale3(at, 1.0 / FACE_WEAR_M)) + 0.3 * noise3(scale3(at, 2.7 / FACE_WEAR_M));
    let patch = noise.mul_add(0.5, 0.5);
    let face = 2.0 * (patch * ao - (1.0 - 0.35 * face_amount));
    edge.max(face)
}

/// The wear field of every texel ([`wear_field`]); NaN where no texel is
/// covered or its material has no wear.
fn wear_fields(samples: &[Option<LowSample>], ids: &[u16], hits: &[V3], baked: &BakeResult, slots: &[MaterialSlot], field: &EdgeField) -> Vec<f64> {
    let mut out = vec![f64::NAN; samples.len()];
    let threads = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get).clamp(1, 8);
    let per = samples.len().div_ceil(threads).max(1);
    std::thread::scope(|scope| {
        for (chunk, part) in out.chunks_mut(per).enumerate() {
            let first = chunk * per;
            scope.spawn(move || {
                for (k, value) in part.iter_mut().enumerate() {
                    let at = first + k;
                    let (Some(Some(sample)), Some(id)) = (samples.get(at), ids.get(at)) else {
                        continue;
                    };
                    let Some(slot) = slots.get(usize::from(*id)).filter(|s| s.values.wear > 0.0) else {
                        continue;
                    };
                    let ao = f64::from(baked.ao_rgb[at * 3]) / 255.0;
                    let hit = hits.get(at).copied().unwrap_or(sample.pos);
                    *value = wear_field(usize::from(*id), slot.values.wear, hit, ao, sample.texel.max(1.0e-9), field);
                }
            });
        }
    });
    out
}

/// The worn share of texel `at`: 0 or 1, and between only on the one texel
/// the wear field crosses 0 in. The field's change to the next texels of the
/// same material sets the ramp, so a texel whose neighbours are
/// on the other side of the line is the only partial one. A texel at an
/// island's border (a neighbour missing) is 0 or 1: there a one-sided change
/// does not say where the line is.
fn wear_mask(wear: &[f64], ids: &[u16], size: usize, at: usize) -> f64 {
    let f0 = wear.get(at).copied().unwrap_or(f64::NAN);
    if f0.is_nan() {
        return 0.0;
    }
    let hard = if f0 > 0.0 { 1.0 } else { 0.0 };
    let id = ids.get(at).copied();
    let read = |i: Option<usize>| i.and_then(|i| wear.get(i).copied().filter(|f| !f.is_nan() && ids.get(i).copied() == id));
    let (x, y) = (at % size, at / size);
    let left = read(x.checked_sub(1).map(|_| at - 1));
    let right = read((x + 1 < size).then_some(at + 1));
    let up = read(y.checked_sub(1).map(|_| at - size));
    let down = read((y + 1 < size).then_some(at + size));
    let (Some(left), Some(right), Some(up), Some(down)) = (left, right, up, down) else {
        return hard;
    };
    // The larger one-sided change on each axis: a curving field does not
    // stretch the ramp over two texels.
    let (gx, gy) = ((right - f0).abs().max((f0 - left).abs()), (down - f0).abs().max((f0 - up).abs()));
    let step = (gx * gx + gy * gy).sqrt();
    if step > 1.0e-9 {
        (f0 / step + 0.5).clamp(0.0, 1.0)
    } else {
        hard
    }
}

/// One detail pattern layer of a recipe: the main pattern or its `detail`.
#[derive(Clone, Copy)]
struct PatternLayer {
    kind: Pattern,
    scale: f64,
    strength: f64,
    relief: f64,
}

impl PatternLayer {
    /// A pattern finer than two texels fades out instead of aliasing.
    fn fade(&self, texel: f64) -> f64 {
        ((self.scale / texel - 2.0) / 2.0).clamp(0.0, 1.0)
    }
}

fn shade_texel(slot: &MaterialSlot, index: usize, sample: &LowSample, hit: V3, ao: f64, worn: f64, field: &EdgeField) -> Texel {
    let r = &slot.recipe;
    let v = &slot.values;
    let at = seeded(index, sample.pos);
    let texel = sample.texel.max(1.0e-12);
    let main = PatternLayer { kind: r.pattern, scale: v.pattern_scale.max(1.0e-6), strength: v.pattern_strength, relief: v.relief };
    let as_layer = |d: &genos_assets::recipe::Detail| PatternLayer { kind: d.pattern, scale: d.scale, strength: d.strength, relief: d.relief };
    let second = r.detail.as_ref().map(as_layer);
    let features = r.features.iter().map(as_layer);
    let mut shade = 1.0;
    let mut grain = 0.0;
    let mut slope = [0.0, 0.0];
    for (k, layer) in [Some(main), second].into_iter().flatten().chain(features).enumerate() {
        let fade = layer.fade(texel);
        if fade <= 0.0 {
            continue;
        }
        let p = pattern(layer.kind, at, sample.normal, layer.scale) * fade;
        shade += 0.3 * layer.strength * p;
        grain += if k == 0 { p } else { 0.5 * p };
        if layer.relief > 0.0 {
            // The height is the pattern; its change across one texel along
            // the texel's tangent and bitangent tilts the normal.
            let height = layer.relief * RELIEF_HEIGHT * layer.scale * fade;
            let step = 0.5 * texel;
            let along = |dir: V3| {
                let p1 = pattern(layer.kind, seeded(index, offset(sample.pos, dir, step)), sample.normal, layer.scale);
                let p0 = pattern(layer.kind, seeded(index, offset(sample.pos, dir, -step)), sample.normal, layer.scale);
                height * (p1 - p0) / (2.0 * step)
            };
            slope[0] += along(sample.tangent);
            slope[1] += along(sample.bitangent);
        }
    }
    // Wear chips and dirt blotches have their own sizes, not the pattern's.
    let mottle = noise3(scale3(at, 1.0 / MOTTLE_M));

    let base = camo_base(r, at);
    let mut albedo = [0, 1, 2].map(|c| (base[c] * shade * v.tint[c]).clamp(0.0, 1.0));
    let mut roughness = (r.roughness + v.roughness_variation * (0.15 * grain + 0.1 * mottle)).clamp(0.02, 1.0);
    let mut metallic = r.metallic;
    let mut mask = 1.0;

    if v.wear > 0.0 {
        // One mask for colour, roughness and metallic: metallic is 0 or 1
        // but on the one antialiased texel at the wear line.
        let w = worn;
        albedo = mix3(albedo, r.wear_color, w);
        roughness = lerp(roughness, r.wear_roughness, w);
        metallic = lerp(metallic, r.wear_metallic, w);
        mask = 1.0 - w;
    }
    if v.dirt > 0.0 {
        let reach = DIRT_REACH_M.max(WEAR_REACH_TEXELS * sample.texel);
        let concave = (field.turning(hit, reach).concave / std::f64::consts::FRAC_PI_2).min(1.0);
        let cavity = (concave + (1.0 - ao) * 0.8).clamp(0.0, 1.0);
        let d = smoothstep(0.0, 1.0, (cavity * v.dirt * 1.6 * (0.75 + 0.25 * mottle)).clamp(0.0, 1.0));
        albedo = mix3(albedo, r.dirt_color, d * 0.85);
        roughness = lerp(roughness, 1.0, d * 0.6);
        if d >= DIRT_CLEARS_METAL {
            metallic = 0.0;
        }
    }
    Texel { albedo, roughness: roughness.clamp(0.0, 1.0), metallic: metallic.clamp(0.0, 1.0), mask, slope }
}

fn offset(p: V3, dir: V3, by: f64) -> V3 {
    [p[0] + dir[0] * by, p[1] + dir[1] * by, p[2] + dir[2] * by]
}

fn camo_color(colors: &[[f64; 3]], at: V3, scale: f64) -> [f64; 3] {
    let n = 0.65 * noise3(scale3(at, 1.0 / scale)) + 0.35 * noise3(scale3(at, 2.3 / scale));
    let t = ((n * 0.5 + 0.5) * usize_to_f64(colors.len())).clamp(0.0, usize_to_f64(colors.len()) - 1.0e-9);
    let mut pick = colors.len() - 1;
    for i in 0..colors.len() {
        if t < usize_to_f64(i + 1) {
            pick = i;
            break;
        }
    }
    colors[pick]
}

/// How many samples of the camo field set the coverage thresholds.
const CAMO_SAMPLES: usize = 16_384;
/// The camo field's spread (about one standard deviation): a layer's `edge`
/// of 1 makes its soft edge this wide on each side of the outline.
const CAMO_SPREAD: f64 = 0.25;
/// How much a band's second field thickens it into lobes and breaks it.
const CAMO_BAND_LOBE: f64 = 0.3;
/// The warp the coverage thresholds are measured at.
const CAMO_TABLE_WARP: f64 = 0.6;

/// The base colour a recipe's camo gives at `at` (metres, before the
/// per-material seed), with no tint, weave shade, wear or dirt: what a flat
/// swatch of the print shows. A recipe with no camo gives its `base_color`.
#[must_use]
pub fn camo_base(recipe: &Recipe, at: V3) -> [f64; 3] {
    match &recipe.camo {
        None => recipe.base_color,
        Some(Camo::Bands { colors, scale }) => camo_color(colors, at, *scale),
        Some(Camo::Layers(layers)) => camo_layers(recipe.base_color, layers, at),
    }
}

/// A layered camo: each layer's shapes painted over the colour so far.
fn camo_layers(base: [f64; 3], layers: &[CamoLayer], at: V3) -> [f64; 3] {
    let mut color = base;
    for (i, layer) in layers.iter().enumerate() {
        let shift = usize_to_f64(i) * 37.13;
        let s = layer.stretch;
        let q = [at[0] / (layer.scale * s[0]) + shift, at[1] / (layer.scale * s[1]) - shift * 0.7, at[2] / (layer.scale * s[2]) + shift * 1.3];
        let band = layer.shape == CamoShape::Band;
        let t = camo_threshold(layer.coverage, band);
        let n = if band { camo_band(q, layer.warp) } else { camo_field(q, layer.warp) };
        let soft = (layer.edge * CAMO_SPREAD).max(1.0e-6);
        color = mix3(color, layer.color, smoothstep(t - soft, t + soft, n));
    }
    color
}

/// Domain-warped noise of three octaves: the shapes have ragged, organic
/// outlines, as printed camouflage does.
fn camo_field(q: V3, warp: f64) -> f64 {
    let h = scale3(q, 0.5);
    let w = [noise3(h), noise3([h[0] + 5.2, h[1] + 1.3, h[2] + 2.8]), noise3([h[0] + 1.7, h[1] + 9.2, h[2] + 4.1])];
    let p = [q[0] + warp * w[0], q[1] + warp * w[1], q[2] + warp * w[2]];
    0.6 * noise3(p) + 0.28 * noise3(scale3(p, 2.2)) + 0.12 * noise3(scale3(p, 4.7))
}

/// A band field: the strip along the blob field's middle contour, made
/// thicker and broken by a second field, so the shapes are short hooked
/// strokes with lobes (as on OCP's dark brown), not endless lines.
fn camo_band(q: V3, warp: f64) -> f64 {
    let lobe = camo_field([q[0] * 0.8 + 11.3, q[1] * 0.8 - 7.9, q[2] * 0.8 + 3.1], warp);
    -camo_field(q, warp).abs() + CAMO_BAND_LOBE * lobe
}

/// The field value above which a layer covers about `coverage` of the
/// surface: of the field, or for a band of minus its size.
fn camo_threshold(coverage: f64, band: bool) -> f64 {
    static TABLE: OnceLock<Vec<f64>> = OnceLock::new();
    static BAND: OnceLock<Vec<f64>> = OnceLock::new();
    if coverage <= 0.0 {
        return f64::INFINITY;
    }
    if coverage >= 1.0 {
        return f64::NEG_INFINITY;
    }
    let build = |band: bool| {
        let mut v: Vec<f64> = (0..CAMO_SAMPLES)
            .map(|i| {
                let f = usize_to_f64(i);
                let spread = |k: f64| (f * k).fract() * 400.0;
                let q = [spread(0.618_033_988_7), spread(0.754_877_666_2), spread(0.569_840_290_9)];
                if band {
                    camo_band(q, CAMO_TABLE_WARP)
                } else {
                    camo_field(q, CAMO_TABLE_WARP)
                }
            })
            .collect();
        v.sort_by(f64::total_cmp);
        v
    };
    let table = if band { BAND.get_or_init(|| build(true)) } else { TABLE.get_or_init(|| build(false)) };
    let last = table.len() - 1;
    table[floor_clamped((1.0 - coverage) * usize_to_f64(last), last)]
}

/// The detail pattern at `at`, from -1 to 1. A flat pattern (a weave, a
/// knurl) is drawn in the three axis planes and blended by the normal, so it
/// turns with a curved surface instead of switching plane at 45 degrees.
fn pattern(kind: Pattern, at: V3, normal: V3, scale: f64) -> f64 {
    if let Some(value) = oriented_pattern(kind, at, normal, scale) {
        return value;
    }
    let grain = scale3(at, 1.0 / scale);
    if let Some(value) = solid_pattern(kind, grain) {
        return value;
    }
    let w = normal.map(|c| c.abs().powi(TRIPLANAR_POWER));
    let sum = w[0] + w[1] + w[2];
    let planes = [(at[2], at[1]), (at[0], at[2]), (at[0], at[1])];
    if sum <= 1.0e-12 {
        return planar_pattern(kind, at[0] / scale, at[1] / scale, grain);
    }
    let mut out = 0.0;
    for (k, (u, v)) in planes.into_iter().enumerate() {
        let share = w[k] / sum;
        if share > 0.01 {
            out += share * planar_pattern(kind, u / scale, v / scale, grain);
        }
    }
    out
}

/// A pattern that is laid out by the world's up axis (+Y), not by the
/// surface: MOLLE rows run level on the upright faces, and sole lugs are
/// on the faces that look down.
fn oriented_pattern(kind: Pattern, at: V3, normal: V3, scale: f64) -> Option<f64> {
    let (across, up, depth) = (at[0] / scale, at[1] / scale, at[2] / scale);
    Some(match kind {
        Pattern::Molle => {
            // Webbing 25 mm wide in rows 38 mm apart, bar tacks every
            // 38 mm along the row, the slots between rows dark. A face
            // that looks up or down has no rows.
            let (wx, wz) = (normal[0].abs(), normal[2].abs());
            let upright = (1.0 - normal[1].abs() * 1.6).clamp(0.0, 1.0);
            let sum = wx + wz;
            if upright <= 0.0 || sum <= 1.0e-9 {
                return Some(0.0);
            }
            let row = |along: f64| {
                let phase = up.rem_euclid(1.0);
                let web = smoothstep(0.0, 0.05, phase) * (1.0 - smoothstep(0.61, 0.66, phase));
                let off_tack = (along.rem_euclid(1.0) - 0.5).abs();
                let tack = 1.0 - smoothstep(0.025, 0.045, off_tack);
                2.0 * web - 1.0 + 0.35 * web * tack
            };
            upright * (wx * row(depth) + wz * row(across)) / sum
        }
        Pattern::LugTread => {
            // Lugs: blocks with grooves, each row shifted half a block, on
            // faces that look down; level ribs on the sole's sides.
            let down = (-normal[1]).max(0.0).powi(2);
            let side = 1.0 - normal[1].abs();
            let shift = if (depth.floor() * 0.5).fract().abs() < 0.25 { 0.0 } else { 0.5 };
            let (du, dv) = ((across + shift).rem_euclid(1.0) - 0.5, depth.rem_euclid(1.0) - 0.5);
            let lug = 1.0 - 2.0 * smoothstep(0.30, 0.36, du.abs().max(dv.abs() * 0.8));
            let rib = (2.0 * std::f64::consts::PI * up * 2.5).sin();
            down * lug + side * 0.6 * rib
        }
        Pattern::None | Pattern::FabricWeave | Pattern::NylonWebbing | Pattern::PolymerGrain | Pattern::Stipple | Pattern::Knurling | Pattern::BrushedMetal | Pattern::Parkerized | Pattern::Rubber | Pattern::Leather | Pattern::Skin | Pattern::Ripstop | Pattern::BasketWeave | Pattern::MeshFabric | Pattern::RibbedKnit | Pattern::LoopPile | Pattern::Hair | Pattern::OrangePeel | Pattern::WoodGrain | Pattern::WoodLaminate => return None,
    })
}

/// A pattern that is a solid noise: no plane, no direction to turn.
fn solid_pattern(kind: Pattern, grain: V3) -> Option<f64> {
    Some(match kind {
        Pattern::PolymerGrain => 0.7 * noise3(grain) + 0.3 * noise3(scale3(grain, 2.7)),
        Pattern::Parkerized => 0.6 * noise3(grain) + 0.4 * noise3(scale3(grain, 2.0)),
        Pattern::Rubber => 0.5 * noise3(grain),
        // Pebble grain: raised cells with narrow grooves between them.
        Pattern::Leather => 0.85 * (2.0 * smoothstep(0.0, 0.12, cell_gap(grain)) - 1.0) + 0.15 * noise3(scale3(grain, 4.0)),
        Pattern::LoopPile => 0.6 * (1.0 - 2.0 * noise3(grain).abs()) + 0.4 * noise3(scale3(grain, 2.9)),
        // Strands run along y: the noise changes fast across them and slowly along them.
        Pattern::Hair => 0.7 * noise3([grain[0], grain[1] * 0.03, grain[2]]) + 0.3 * noise3([grain[0] * 2.3, grain[1] * 0.07, grain[2] * 2.3]),
        Pattern::OrangePeel => 0.8 * noise3(grain) + 0.2 * noise3(scale3(grain, 2.3)),
        Pattern::WoodGrain => {
            // Rings round an axis along z, off the part's centre, warped
            // slowly along the length; fine fibres stretched along z.
            let warp = 0.6 * noise3([grain[0] * 0.15, grain[1] * 0.15, grain[2] * 0.02]);
            let r = ((grain[0] + 31.0).powi(2) + (grain[1] + 17.0).powi(2)).sqrt() + warp;
            let ring = r.rem_euclid(1.0);
            let late = smoothstep(0.55, 0.8, ring) * (1.0 - smoothstep(0.9, 1.0, ring));
            0.75 * (2.0 * late - 1.0) + 0.25 * noise3([grain[0] * 6.0, grain[1] * 6.0, grain[2] * 0.25])
        }
        Pattern::WoodLaminate => {
            // Plies along x, wavy along y and z; each ply its own shade.
            let x = grain[0] + 0.35 * noise3([grain[1] * 0.05, grain[2] * 0.03, 3.5]);
            let ply = x.floor();
            let shade = if (ply * 0.5).fract().abs() < 0.25 { -0.7 } else { 0.55 };
            let edge = (x - ply - 0.5).abs() * 2.0;
            shade + 0.25 * (2.0 * hash3(ply, 3.0, 9.0) - 1.0) - 0.2 * smoothstep(0.85, 1.0, edge) + 0.1 * noise3([grain[0] * 4.0, grain[1] * 4.0, grain[2] * 0.2])
        }
        Pattern::None | Pattern::FabricWeave | Pattern::NylonWebbing | Pattern::Stipple | Pattern::Knurling | Pattern::BrushedMetal | Pattern::Skin | Pattern::Ripstop | Pattern::BasketWeave | Pattern::MeshFabric | Pattern::RibbedKnit | Pattern::Molle | Pattern::LugTread => return None,
    })
}

/// A flat pattern at plane coordinates `(u, v)`, in periods.
fn planar_pattern(kind: Pattern, u: f64, v: f64, grain: V3) -> f64 {
    use std::f64::consts::PI;
    match kind {
        Pattern::FabricWeave => {
            let over = parity(u, v);
            let thread = if over { (PI * v.rem_euclid(1.0)).sin() } else { (PI * u.rem_euclid(1.0)).sin() };
            (thread * 2.0 - 1.0) * 0.8 + 0.2 * noise3([u * 0.25, v * 0.25, 0.5])
        }
        Pattern::NylonWebbing => 0.8 * (2.0 * (PI * u).sin().abs() - 1.0) + 0.2 * noise3([u * 0.2, v * 6.0, 1.5]),
        Pattern::Stipple => 1.0 - 2.0 * smoothstep(0.18, 0.38, cell_distance(u, v)),
        Pattern::Knurling => {
            let rise = (PI * (u + v)).sin();
            let fall = (PI * (u - v)).sin();
            2.0 * (rise * fall).abs().sqrt() - 1.0
        }
        Pattern::BrushedMetal => 0.6 * noise3([u * 0.04, v, 2.5]) + 0.4 * noise3([u * 0.015, v * 3.1, 3.5]),
        Pattern::Skin => {
            let pore = 1.0 - smoothstep(0.06, 0.2, cell_distance(u, v));
            0.6 * noise3(scale3(grain, 0.05)) - 0.8 * pore
        }
        Pattern::Ripstop => {
            // Thicker threads every period, both ways, over a flat weave.
            let line = |x: f64| 1.0 - smoothstep(0.035, 0.075, (x - x.round()).abs());
            1.2 * line(u).max(line(v)) - 0.2 + 0.1 * noise3([u * 3.0, v * 3.0, 4.5])
        }
        Pattern::BasketWeave => {
            // Pairs of threads over and under: a coarse Cordura-like weave with slub.
            let thread = if parity(u * 0.5, v * 0.5) { (PI * v.rem_euclid(1.0)).sin() } else { (PI * u.rem_euclid(1.0)).sin() };
            0.75 * (thread * 2.0 - 1.0) + 0.25 * noise3([u * 0.7, v * 0.7, 5.5])
        }
        Pattern::MeshFabric => {
            // Round holes in rows, each row shifted half a hole.
            let shift = if (v.floor() * 0.5).fract().abs() < 0.25 { 0.0 } else { 0.5 };
            let (du, dv) = ((u + shift).rem_euclid(1.0) - 0.5, v.rem_euclid(1.0) - 0.5);
            1.6 * smoothstep(0.26, 0.34, (du * du + dv * dv).sqrt()) - 1.0
        }
        Pattern::RibbedKnit => 0.75 * (2.0 * (PI * u).sin().abs() - 1.0) + 0.25 * (2.0 * PI * (v * 2.0 + 0.5 * u.rem_euclid(1.0))).sin(),
        Pattern::None | Pattern::PolymerGrain | Pattern::Parkerized | Pattern::Rubber | Pattern::Leather | Pattern::LoopPile | Pattern::Hair | Pattern::OrangePeel | Pattern::Molle | Pattern::LugTread | Pattern::WoodGrain | Pattern::WoodLaminate => 0.0,
    }
}

fn parity(u: f64, v: f64) -> bool {
    let s = u.floor() + v.floor();
    (s * 0.5).fract().abs() < 0.25
}

/// The distance from (u, v) to the jittered point of its grid cell.
fn cell_distance(u: f64, v: f64) -> f64 {
    let (cu, cv) = (u.floor(), v.floor());
    let jx = 0.2 + 0.6 * hash3(cu, cv, 7.0);
    let jy = 0.2 + 0.6 * hash3(cu, cv, 13.0);
    let (dx, dy) = (u - cu - jx, v - cv - jy);
    (dx * dx + dy * dy).sqrt()
}

/// The gap between the nearest and the second nearest jittered cell point of
/// a 3D grid (Worley F2 - F1): 0 on a cell border, larger inside a cell.
fn cell_gap(p: V3) -> f64 {
    let base = p.map(f64::floor);
    let (mut f1, mut f2) = (f64::INFINITY, f64::INFINITY);
    for dx in [-1.0, 0.0, 1.0] {
        for dy in [-1.0, 0.0, 1.0] {
            for dz in [-1.0, 0.0, 1.0] {
                let c = [base[0] + dx, base[1] + dy, base[2] + dz];
                let q = [c[0] + hash3(c[0], c[1], c[2]), c[1] + hash3(c[0], c[1], c[2] + 91.0), c[2] + hash3(c[0], c[1] + 53.0, c[2])];
                let d = ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)).sqrt();
                if d < f1 {
                    f2 = f1;
                    f1 = d;
                } else if d < f2 {
                    f2 = d;
                }
            }
        }
    }
    f2 - f1
}

pub(crate) fn scale3(p: V3, k: f64) -> V3 {
    [p[0] * k, p[1] * k, p[2] * k]
}

/// A value in 0 to 1 from three whole numbers held as floats.
fn hash3(x: f64, y: f64, z: f64) -> f64 {
    let mut h = 0x9E37_79B9_7F4A_7C15_u64;
    for v in [x, y, z] {
        h ^= (v + 0.0).to_bits();
        h = h.wrapping_mul(0xBF58_4767_1CE4_E5B9);
        h ^= h >> 29;
        h = h.wrapping_mul(0x94D0_49BB_1331_11EB);
        h ^= h >> 32;
    }
    f64::from(u32::try_from(h >> 32).unwrap_or(0)) / 4_294_967_296.0
}

/// Smooth value noise, -1 to 1.
pub(crate) fn noise3(p: V3) -> f64 {
    let base = p.map(f64::floor);
    let f = [0, 1, 2].map(|k| {
        let t = p[k] - base[k];
        t * t * (3.0 - 2.0 * t)
    });
    let corner = |dx: f64, dy: f64, dz: f64| hash3(base[0] + dx, base[1] + dy, base[2] + dz);
    let x00 = lerp(corner(0.0, 0.0, 0.0), corner(1.0, 0.0, 0.0), f[0]);
    let x10 = lerp(corner(0.0, 1.0, 0.0), corner(1.0, 1.0, 0.0), f[0]);
    let x01 = lerp(corner(0.0, 0.0, 1.0), corner(1.0, 0.0, 1.0), f[0]);
    let x11 = lerp(corner(0.0, 1.0, 1.0), corner(1.0, 1.0, 1.0), f[0]);
    let y0 = lerp(x00, x10, f[1]);
    let y1 = lerp(x01, x11, f[1]);
    lerp(y0, y1, f[2]) * 2.0 - 1.0
}

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

fn mix3(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    [lerp(a[0], b[0], t), lerp(a[1], b[1], t), lerp(a[2], b[2], t)]
}

pub(crate) fn smoothstep(e0: f64, e1: f64, x: f64) -> f64 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Linear to sRGB (IEC 61966-2-1).
fn srgb(c: f64) -> f64 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

/// Write `<name>_<kind>.png` files and the legend into `dir`. Returns the paths.
///
/// # Errors
/// A file cannot be written.
pub fn write_outputs(dir: &Path, name: &str, maps: &MaterialMaps) -> Result<MaterialFiles, String> {
    let file = |kind: &str, ext: &str| dir.join(format!("{name}_{kind}.{ext}"));
    let files = MaterialFiles {
        albedo: file("albedo", "png"),
        orm: file("orm", "png"),
        material_id: file("material_id", "png"),
        tint_mask: file("tint_mask", "png"),
        legend: file("materials", "json"),
    };
    if let Some(finish) = &maps.finish {
        crate::build_asset::write_png(&file("albedo_clean", "png"), &finish.albedo_rgb, maps.size)?;
        crate::build_asset::write_png(&file("orm_clean", "png"), &finish.orm_rgb, maps.size)?;
        let path = file("finish", "png");
        std::fs::write(&path, crate::raster::png_rgba(&finish.finish_rgba, maps.size, maps.size)).map_err(|e| format!("could not write {}: {e}", path.display()))?;
    }
    crate::build_asset::write_png(&files.albedo, &maps.albedo_rgb, maps.size)?;
    crate::build_asset::write_png(&files.orm, &maps.orm_rgb, maps.size)?;
    crate::build_asset::write_png(&files.material_id, &maps.id_rgb, maps.size)?;
    std::fs::write(&files.tint_mask, crate::raster::png_rgba(&maps.tint_rgba, maps.size, maps.size)).map_err(|e| format!("could not write {}: {e}", files.tint_mask.display()))?;
    std::fs::write(&files.legend, genos_json::encode(&maps.legend())).map_err(|e| format!("could not write {}: {e}", files.legend.display()))?;
    Ok(files)
}

/// The files [`write_outputs`] wrote.
#[derive(Clone, Debug)]
pub struct MaterialFiles {
    pub albedo: PathBuf,
    pub orm: PathBuf,
    pub material_id: PathBuf,
    pub tint_mask: PathBuf,
    pub legend: PathBuf,
}

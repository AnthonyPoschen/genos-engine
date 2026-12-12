//! Expand a baked material legend into resident layers once at mesh open.
//! The renderer only needs the two controls thereafter.
use genos_meshkernel::finish::{legend_materials, FinishMaterial};
use genos_render::{FinishTexel, SurfaceBatch};
use genos_scene::{SnapshotMaps, SnapshotTexture};

/// Current preview overrides, independent of geometry and of the baked maps.
#[must_use]
pub fn controls(name: &str) -> Option<[f32; 2]> {
    crate::weapon_finish::get(name).map(|f| [f32::from(f.wear) / 255.0, f32::from(f.dirt) / 255.0])
}

fn byte(v: f64) -> u8 {
    let value = (v.clamp(0.0, 1.0) * 255.0).round();
    // Only the small legend passes through here, once per material.
    (0..=u8::MAX).find(|&b| f64::from(b) >= value).unwrap_or_default()
}

fn srgb(v: f64) -> u8 {
    byte(if v <= 0.003_130_8 { 12.92 * v } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 })
}

fn material(m: FinishMaterial) -> FinishTexel {
    let [r, g, b] = m.wear_color.map(srgb);
    let [dr, dg, db] = m.dirt_color.map(srgb);
    FinishTexel {
        worn: [r, g, b, byte(m.wear_metallic)],
        dirt: [dr, dg, db, 0],
        params: [if m.wears { 0 } else { 255 }, 0, byte(m.wear_roughness), if m.dirties { 255 } else { 0 }],
        ..FinishTexel::default()
    }
}

fn pixel(t: &SnapshotTexture, i: usize) -> Option<[u8; 4]> {
    t.rgba.get(i * 4..i * 4 + 4)?.try_into().ok()
}

/// Add a finishable surface if this albedo has complete, compatible siblings.
/// Other materials retain the viewer's ordinary full-resolution draw.
pub fn add_surface(world: &mut SurfaceBatch<'_>, maps: &SnapshotMaps) -> Option<usize> {
    let baked = maps.texture.as_deref()?;
    let stem = baked.path.strip_suffix("_albedo.png")?;
    let (w, h) = (baked.width, baked.height);
    if w == 0 || h == 0 || w > 1024 || h > 4096 {
        return None;
    }
    let finish = format!("{stem}_finish.png");
    if !std::path::Path::new(&finish).is_file() { return None; }
    let read = |suffix: &str| crate::mesh_snapshot::texture_at(&format!("{stem}{suffix}"), w.max(h))
        .filter(|t| (t.width, t.height) == (w, h));
    let (clean, orm, full) = crate::native_mesh::textures::together(
        || read("_albedo_clean.png"), || read("_orm_clean.png"), || crate::mesh_snapshot::texture_at(&finish, u32::MAX),
    );
    let (clean, orm, full) = (clean?, orm?, full?);
    let mask = nearest(&full.rgba, full.width, full.height, w, h)?;
    let legend = std::fs::read_to_string(format!("{stem}_materials.json")).ok()?;
    let palette: Vec<_> = legend_materials(&legend).ok()?.into_iter().map(material).collect();
    let mut texels = Vec::with_capacity(mask.len() / 4);
    for (i, &[threshold, cavity, index, coverage]) in mask.as_chunks::<4>().0.iter().enumerate() {
        let mut t = palette.get(usize::from(index)).copied().unwrap_or_else(|| material(FinishMaterial::CLEAN));
        let [ao, rough, metal, _] = pixel(&orm, i)?;
        let sample = |img: Option<&SnapshotTexture>| img.filter(|s| (s.width, s.height) == (w, h)).and_then(|s| pixel(s, i));
        t.baked = pixel(baked, i)?;
        t.baked[3] = sample(maps.metallic_map.as_deref()).map_or(metal, |p| p[0]);
        t.clean = pixel(&clean, i)?;
        t.clean[3] = metal;
        t.normal = sample(maps.normal_map.as_deref()).unwrap_or([128, 128, 255, 255]);
        t.normal[2] = ao;
        t.normal[3] = sample(maps.roughness_map.as_deref()).map_or(rough, |p| p[0]);
        t.params[0] = if t.params[0] == 0 && coverage != 0 && threshold != 0 { threshold } else { 255 };
        t.params[1] = rough;
        if coverage == 0 {
            t.params[3] = 0;
        }
        t.dirt[3] = cavity;
        texels.push(t);
    }
    world.add_finish_surface(w, h, &texels)
}

/// `rgba` (`width` x `height`) taken down to `w` x `h` by whole steps, one
/// texel of each block.
pub(crate) fn nearest(rgba: &[u8], width: u32, height: u32, w: u32, h: u32) -> Option<Vec<u8>> {
    if w == 0 || h == 0 || !width.is_multiple_of(w) || !height.is_multiple_of(h) {
        return None;
    }
    let (sx, sy) = (usize::try_from(width / w).ok()?, usize::try_from(height / h).ok()?);
    let (width, w, h) = (usize::try_from(width).ok()?, usize::try_from(w).ok()?, usize::try_from(h).ok()?);
    let mut out = Vec::with_capacity(w * h * 4);
    for row in 0..h {
        for col in 0..w {
            let at = ((row * sy) * width + col * sx) * 4;
            out.extend_from_slice(rgba.get(at..at + 4)?);
        }
    }
    Some(out)
}

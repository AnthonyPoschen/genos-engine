//! Transfer the material slots of a prepared draw without decoding maps during attachment.
use super::{AtlasRows, MaterialAtlas, Shelf, Surface, World, SHELF_WIDTH};
use std::collections::HashMap;

type Rect = [u32; 4];

/// Packed RGBA tiles from a temporary world. Slots keep their source order.
/// Draws, lighting and poses remain the caller's responsibility.
#[derive(Clone, Debug)]
pub struct PreparedSurfaces {
    slots: Vec<Surface>,
    color: Tiles,
    normal: Tiles,
}

#[derive(Clone, Debug, Default)]
struct Tiles {
    pixels: HashMap<Rect, Vec<u8>>,
    placed: HashMap<Rect, Rect>,
}

impl Tiles {
    fn capture(&mut self, atlas: &MaterialAtlas, rect: Rect) {
        let [x, y, w, h] = rect;
        if w == 0 || self.pixels.contains_key(&rect) {
            return;
        }
        // An invalid tile is left empty so append can reject the batch
        // before touching the destination.
        let bytes = self.pixels.entry(rect).or_default();
        if atlas.block_format != 0
            || w > SHELF_WIDTH
            || h == 0
            || x > atlas.width
            || w > atlas.width - x
            || y > atlas.height
            || h > atlas.height - y
            || u64::from(atlas.width) * u64::from(atlas.height) > (atlas.rgba.len() / 4) as u64
        {
            return;
        }
        let pitch = atlas.width as usize * 4;
        let len = w as usize * 4;
        bytes.reserve_exact(len * h as usize);
        for row in y..y + h {
            let start = row as usize * pitch + x as usize * 4;
            bytes.extend_from_slice(&atlas.rgba[start..start + len]);
        }
    }

    fn compatible(&self, atlas: &MaterialAtlas) -> bool {
        self.pixels.is_empty()
            || (atlas.block_format == 0 && self.pixels.values().all(|pixels| !pixels.is_empty()))
    }

    fn matches(&self, atlas: &MaterialAtlas, source: Rect, current: Rect) -> bool {
        let [_, _, w, h] = source;
        if w == 0 {
            return source == current;
        }
        let Some(bytes) = self.pixels.get(&source) else {
            return false;
        };
        atlas.block_format == 0
            && !bytes.is_empty()
            && Shelf::resident(
                atlas.width,
                &atlas.rgba,
                std::iter::once(current),
                w,
                h,
                bytes,
            )
            .is_some()
    }

    fn place(
        &mut self,
        source: Rect,
        atlas: &mut MaterialAtlas,
        rows: &mut AtlasRows,
        changed: &mut bool,
        resident: impl Iterator<Item = Rect>,
    ) -> Rect {
        let [_, _, w, h] = source;
        if w == 0 {
            return source;
        }
        *self.placed.entry(source).or_insert_with(|| {
            let pixels = self.pixels.remove(&source).unwrap_or_default();
            Shelf::append(atlas, rows, changed, (w, h, pixels), resident)
        })
    }
}

impl PreparedSurfaces {
    /// Extract the complete stored rectangles, including hidden finish layers.
    #[must_use]
    pub fn from_world(source: &World) -> Self {
        let mut color = Tiles::default();
        let mut normal = Tiles::default();
        for surface in &source.surfaces {
            let (c, n) = surface.packed_tiles();
            color.capture(&source.color_atlas, c);
            normal.capture(&source.normal_atlas, n);
        }
        Self {
            slots: source.surfaces.clone(),
            color,
            normal,
        }
    }

    /// Check a candidate set of slots without requiring the packed tiles
    /// to live at the same offsets as in the preparation world.
    #[must_use]
    pub fn matches(&self, world: &World, indices: std::ops::Range<usize>) -> bool {
        let Some(slots) = world.surfaces.get(indices) else {
            return false;
        };
        let glass = |s: &Surface| {
            s.glass
                .map(|g| [g.opacity, g.ior, g.thickness_mm].map(f32::to_bits))
        };
        slots.len() == self.slots.len()
            && self.slots.iter().zip(slots).all(|(a, b)| {
                let (ac, an) = a.packed_tiles();
                let (bc, bn) = b.packed_tiles();
                a.material_flags == b.material_flags
                    && a.drain_percent == b.drain_percent
                    && a.cutoff.to_bits() == b.cutoff.to_bits()
                    && a.mirror == b.mirror
                    && a.two_sided == b.two_sided
                    && a.roughness.to_bits() == b.roughness.to_bits()
                    && a.metallic.to_bits() == b.metallic.to_bits()
                    && glass(a) == glass(b)
                    && self.color.matches(&world.color_atlas, ac, bc)
                    && self.normal.matches(&world.normal_atlas, an, bn)
            })
    }

    /// Append contiguous slots while reusing identical tiles already in the world.
    /// # Errors
    /// Returns an error for unsupported block images or invalid source rectangles.
    pub fn append(mut self, world: &mut World) -> Result<(), String> {
        if !self.color.compatible(&world.color_atlas)
            || !self.normal.compatible(&world.normal_atlas)
        {
            return Err("prepared surfaces need valid RGBA tiles".into());
        }
        world.batch_surfaces(|batch| {
            for mut surface in self.slots {
                let (color, normal) = surface.packed_tiles();
                let c = self.color.place(
                    color,
                    batch.color,
                    batch.color_rows,
                    &mut batch.color_changed,
                    batch.surfaces.iter().map(|s| s.packed_tiles().0),
                );
                let n = self.normal.place(
                    normal,
                    batch.normal,
                    batch.normal_rows,
                    &mut batch.normal_changed,
                    batch.surfaces.iter().map(|s| s.packed_tiles().1),
                );
                surface.color[..2].copy_from_slice(&c[..2]);
                surface.normal[..2].copy_from_slice(&n[..2]);
                batch.surfaces.push(surface);
            }
        });
        Ok(())
    }
}

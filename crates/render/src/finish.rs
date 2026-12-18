//! Runtime surface finishes. Four colour tiles and two linear tiles sit
//! side by side in the existing atlases. Ordinary surfaces use no extra
//! space. The instance carries the two controls in its material word.
use crate::{gate, Surface, SurfaceBatch, World, MAT_ALPHA_METAL, MAT_BASE, MAT_NORMAL_ROUGH, MAT_PBR};

// Keep in step with gbuffer.frag. Bits 0..5 are ordinary material flags.
const LAYERS: u32 = 1 << 6;
const ACTIVE: u32 = 1 << 7;
const CONTROLS: u32 = ACTIVE | (0xffff << 8);

/// One texel of a finishable, opaque surface. Colour channels are sRGB.
/// All other channels are linear bytes.
#[derive(Clone, Copy, Debug, Default)]
pub struct FinishTexel {
    /// Original RGB, metallic. Shown until an override is set.
    pub baked: [u8; 4],
    /// Clean RGB, metallic.
    pub clean: [u8; 4],
    /// Exposed substrate RGB, metallic.
    pub worn: [u8; 4],
    /// Dirt RGB, cavity.
    pub dirt: [u8; 4],
    /// Tangent normal XY, ambient occlusion, original roughness.
    pub normal: [u8; 4],
    /// Wear threshold (1..=254, 255 never), clean and exposed roughness,
    /// and whether this texel accumulates dirt (255 yes, 0 no).
    pub params: [u8; 4],
}

impl World {
    /// Add resident finish layers for an opaque draw. Returns the surface
    /// index, or None for invalid dimensions, data or a cooked atlas.
    /// The four adjacent colour tiles must fit a 4096-pixel atlas row.
    pub fn add_finish_surface(&mut self, w: u32, h: u32, texels: &[FinishTexel]) -> Option<usize> {
        self.batch_surfaces(|batch| batch.add_finish_surface(w, h, texels))
    }
}

impl SurfaceBatch<'_> {
    /// Batched form of [`World::add_finish_surface`].
    pub fn add_finish_surface(&mut self, w: u32, h: u32, texels: &[FinishTexel]) -> Option<usize> {
        if !(1..=1024).contains(&w) || !(1..=4096).contains(&h) || usize::try_from(w * h).ok()? != texels.len() {
            return None;
        }
        let mut color = Vec::with_capacity(texels.len() * 16);
        let mut normal = Vec::with_capacity(texels.len() * 8);
        for row in texels.chunks_exact(usize::try_from(w).ok()?) {
            color.extend(row.iter().flat_map(|t| t.baked));
            color.extend(row.iter().flat_map(|t| t.clean));
            color.extend(row.iter().flat_map(|t| t.worn));
            color.extend(row.iter().flat_map(|t| t.dirt));
            normal.extend(row.iter().flat_map(|t| t.normal));
            normal.extend(row.iter().flat_map(|t| t.params));
        }
        let index = self.add_pbr_surface(
            (w * 4, h, color), Some((w * 2, h, normal)), 1.0, 0.0,
            MAT_BASE | MAT_PBR | MAT_ALPHA_METAL | MAT_NORMAL_ROUGH | LAYERS,
        )?;
        // Normal sampling, wrapping and mip selection use one tile's extent.
        self.surfaces[index].color[2] = w;
        self.surfaces[index].normal[2] = w;
        Some(index)
    }
}

impl Surface {
    /// Atlas storage includes every finish layer. The shader rectangles name only the first.
    pub(crate) fn packed_tiles(&self) -> ([u32; 4], [u32; 4]) {
        let (mut color, mut normal) = (self.color, self.normal);
        if self.material_flags & LAYERS != 0 {
            color[2] = color[2].saturating_mul(4);
            normal[2] = normal[2].saturating_mul(2);
        }
        (color, normal)
    }

    /// Update [wear, dirt] for the next draw. None restores the authored
    /// material. No texture work. Returns false on an ordinary surface.
    pub fn set_finish(&mut self, value: Option<[f32; 2]>) -> bool {
        if self.material_flags & LAYERS == 0 {
            return false;
        }
        self.material_flags &= !CONTROLS;
        if let Some([wear, dirt]) = value.filter(|_| gate::guard(gate::RUNTIME_FINISH)) {
            let byte = |v| u32::from(crate::gltf_draw::quantize_u8(v));
            self.material_flags |= ACTIVE | byte(wear) << 8 | byte(dirt) << 16;
        }
        true
    }
}

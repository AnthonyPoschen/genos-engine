//! Keep sampled ancestors while the heap has room. All its GPU references retire
//! before the swap, so the saved images can be released on allocation pressure.
use super::{atlas, Buffer, Gpu, Image, Memory, StreamPage, StreamSource, World};
use std::mem::swap;

pub(super) struct Saved {
    color: Image,
    normal: Image,
    size: [(u32, u32); 2],
    layout: [u32; 2],
    cleared: [bool; 2],
    format: [i32; 2],
    mips: [u32; 2],
    linear: u32,
    lod: [u32; 2],
    atlas_layout: [atlas::Layout; 2],
    atlas_readback: Buffer,
    page_readback: Buffer,
    color_key: u64,
    normal_key: u64,
    keys: Vec<u64>,
    sources: Vec<StreamSource>,
    pages: Vec<StreamPage>,
    demand: crate::material_stream::DemandCache,
    streamer: genos_load::Streamer,
}

impl Saved {
    fn empty(gpu: &Gpu) -> Self {
        let settings = gpu.materials;
        Self {
            color: Image::empty(),
            normal: Image::empty(),
            size: [(1, 1); 2],
            layout: [0; 2],
            cleared: [false; 2],
            format: [37; 2],
            mips: [1; 2],
            linear: 0,
            lod: [0; 2],
            atlas_layout: [atlas::Layout::DIRECT; 2],
            atlas_readback: Buffer::empty(),
            page_readback: Buffer::empty(),
            color_key: 0,
            normal_key: 0,
            keys: Vec::new(),
            sources: Vec::new(),
            pages: Vec::new(),
            demand: gpu.demand_cache.empty_peer(),
            streamer: genos_load::Streamer::new(
                settings.quality_floor(),
                settings.mip_bias,
                settings.dwell_frames,
            ),
        }
    }

    fn swap(&mut self, gpu: &mut Gpu) {
        swap(&mut self.color, &mut gpu.sampled_color);
        swap(&mut self.normal, &mut gpu.sampled_normal);
        swap(&mut self.size, &mut gpu.sampled_size);
        swap(&mut self.layout, &mut gpu.sampled_layout);
        swap(&mut self.cleared, &mut gpu.sampled_cleared);
        swap(&mut self.format, &mut gpu.sampled_format);
        swap(&mut self.mips, &mut gpu.sampled_mips);
        swap(&mut self.linear, &mut gpu.atlas_linear);
        swap(&mut self.lod, &mut gpu.atlas_lod);
        swap(&mut self.atlas_layout, &mut gpu.atlas_layout);
        swap(&mut self.atlas_readback, &mut gpu.atlas_readback);
        swap(&mut self.page_readback, &mut gpu.page_readback);
        swap(&mut self.color_key, &mut gpu.material_key);
        swap(&mut self.normal_key, &mut gpu.normal_key);
        swap(&mut self.keys, &mut gpu.stream_keys);
        swap(&mut self.sources, &mut gpu.stream_sources);
        swap(&mut self.pages, &mut gpu.stream_pages);
        swap(&mut self.demand, &mut gpu.demand_cache);
        swap(&mut self.streamer, &mut gpu.streamer);
    }

    fn release(mut self, gpu: &Gpu) {
        gpu.destroy_image(&mut self.color);
        gpu.destroy_image(&mut self.normal);
        gpu.destroy_buffer(&mut self.atlas_readback);
        gpu.destroy_buffer(&mut self.page_readback);
        for page in &mut self.pages {
            gpu.free_page(page);
        }
    }
}

impl Gpu {
    pub(super) fn save_materials(&mut self, preview: &World, depth: usize) -> Result<(), String> {
        if self.stream_sources.is_empty() {
            return Ok(());
        }
        // Allow one complete sampled chain and its temporary upload images.
        let reserve = [&preview.color_atlas, &preview.normal_atlas]
            .into_iter()
            .chain(preview.stream_textures.iter().map(|t| &t.atlas))
            .map(|a| {
                let blocks: u64 = a.block_mips.iter()
                    .map(|m| u64::try_from(m.rgba.len()).unwrap_or(u64::MAX))
                    .sum();
                let rgba = u64::try_from(a.rgba.len()).unwrap_or(u64::MAX);
                rgba.saturating_mul(3).max(blocks.saturating_mul(2))
            })
            .sum::<u64>();
        let Some((budget, used)) = self.heap_override.or_else(|| self.heap_usage()) else {
            return Ok(());
        };
        if used.saturating_add(reserve) > budget.saturating_sub(self.vram.headroom) {
            return Ok(());
        }
        let mut saved = Box::new(Saved::empty(self));
        saved.swap(self);
        let mut parents = self.saved_materials.take();
        parents.push((depth, saved));
        self.saved_materials.set(parents);
        self.sampled_color = self.make_atlas_image(1, 1, 37, 1)?;
        self.sampled_normal = self.make_atlas_image(1, 1, 37, 1)?;
        self.atlas_readback = self.make_buffer(4, 0x2, Memory::Readback)?;
        self.page_readback = self.make_buffer(4, 0x2, Memory::Readback)?;
        self.write_buffer(&self.atlas_readback, &[0; 4])?;
        self.write_buffer(&self.page_readback, &[0; 4])
    }

    pub(super) fn trim_materials(&self, depth: usize) {
        let mut parents = self.saved_materials.take();
        while parents.last().is_some_and(|(level, _)| *level >= depth) {
            if let Some((_, saved)) = parents.pop() {
                saved.release(self);
            }
        }
        self.saved_materials.set(parents);
    }

    pub(super) fn restore_materials(&mut self, world: &World, depth: usize) -> bool {
        self.trim_materials(depth + 1);
        let mut parents = self.saved_materials.take();
        let saved = parents.pop_if(|(level, _)| *level == depth);
        self.saved_materials.set(parents);
        let Some((_, mut saved)) = saved else { return false };
        saved.swap(self);
        let matched = self.materials_current(world);
        if !matched {
            saved.swap(self);
        } else {
            self.apply_material_settings(self.materials);
            self.release_transfer_staging();
        }
        saved.release(self);
        matched
    }

    pub(super) fn discard_saved_materials(&self) -> bool {
        let parents = self.saved_materials.take();
        let released = !parents.is_empty();
        for (_, saved) in parents {
            saved.release(self);
        }
        released
    }
}

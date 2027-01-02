use super::{check, pass_sync, Gpu, Handle};
use crate::material_stream::{Chain, MipLevel};
use std::ffi::c_void;

const MODE_BYTES: usize = 48;
pub(super) const MODE_SIZE: u64 = MODE_BYTES as u64;

impl Gpu {
    /// Finest usable mips whose device image already holds a copy and whose
    /// atlas blit is stale.
    pub(super) fn ready_to_show(&self, show_copies: bool) -> Vec<(usize, u32)> {
        let mut out = Vec::new();
        for source in &self.stream_sources {
            let Some(level) = self.streamer.finest_resident(source.index) else {
                continue;
            };
            // A newly selected mesh can introduce the first use of an atlas
            // already showing its 1x1 mip. Copies earlier in this command
            // buffer are visible to the blit. The draw waits on its semaphore.
            let level = if show_copies && source.sampled {
                (0..level).find(|&mip| self.page_copied(source.index, mip)).unwrap_or(level)
            } else {
                level
            };
            if source.shown == Some(level) {
                continue;
            }
            if self.page_copied(source.index, level) {
                out.push((source.index, level));
            }
        }
        out
    }

    fn page_copied(&self, index: usize, level: u32) -> bool {
        self.stream_pages
            .iter()
            .any(|page| page.index == index && page.level == level && page.copied)
    }

    pub(super) fn write_atlas_mode(&self) -> Result<(), String> {
        let layouts = if crate::gate::guard(crate::gate::ATLAS_STRIPS) {
            self.atlas_layout
        } else {
            [Layout::DIRECT; 2]
        };
        let words = [
            self.atlas_linear,
            self.atlas_lod[0],
            self.atlas_lod[1],
            self.last_lod(true),
            self.last_lod(false),
            self.materials.anisotropy.taps(),
            layouts[0].base,
            layouts[1].base,
            layouts[0].grid[0],
            layouts[0].grid[1],
            layouts[1].grid[0],
            layouts[1].grid[1],
        ];
        let mut bytes = [0; MODE_BYTES];
        for (dst, word) in bytes.chunks_exact_mut(4).zip(words) {
            dst.copy_from_slice(&word.to_le_bytes());
        }
        self.write_buffer(&self.atlas_mode, &bytes)
    }

    pub(super) fn make_sampler(&self) -> Result<Handle, String> {
        self.make_atlas_sampler(false)
    }

    pub(super) fn make_atlas_sampler(&self, linear: bool) -> Result<Handle, String> {
        #[repr(C)]
        struct Info {
            s_type: i32,
            next: *const c_void,
            flags: u32,
            mag: i32,
            min: i32,
            mip: i32,
            addr_u: i32,
            addr_v: i32,
            addr_w: i32,
            bias: f32,
            aniso: u32,
            max_aniso: f32,
            compare: u32,
            compare_op: i32,
            min_lod: f32,
            max_lod: f32,
            border: [f32; 4],
            unnorm: u32,
        }
        let info = Info {
            s_type: 31,
            next: std::ptr::null(),
            flags: 0,
            mag: i32::from(linear),
            min: i32::from(linear),
            mip: 0,
            addr_u: 2,
            addr_v: 2,
            addr_w: 2,
            bias: 0.0,
            aniso: 0,
            max_aniso: 1.0,
            compare: 0,
            compare_op: 0,
            min_lod: 0.0,
            max_lod: 16.0,
            border: [0.0; 4],
            unnorm: 0,
        };
        let mut sampler = std::ptr::null_mut();
        unsafe {
            check(
                (self.fns.create_sampler)(
                    self.device,
                    &info as *const Info as *const u8,
                    std::ptr::null(),
                    &mut sampler,
                ),
                "sampler",
            )?;
        }
        Ok(sampler)
    }

    /// Copy a block page into one mip of the atlas. Both images are the same size.
    pub(super) fn copy_same_size(
        &self,
        src: Handle,
        dst: Handle,
        width: u32,
        height: u32,
        dst_mip: u32,
    ) {
        #[repr(C)]
        struct Sub {
            aspect: u32,
            mip: u32,
            layer: u32,
            count: u32,
        }
        #[repr(C)]
        struct Off {
            x: i32,
            y: i32,
            z: i32,
        }
        #[repr(C)]
        struct Ext {
            w: u32,
            h: u32,
            d: u32,
        }
        #[repr(C)]
        struct Copy {
            src: Sub,
            src_off: Off,
            dst: Sub,
            dst_off: Off,
            extent: Ext,
        }
        let copy = Copy {
            src: Sub {
                aspect: 1,
                mip: 0,
                layer: 0,
                count: 1,
            },
            src_off: Off { x: 0, y: 0, z: 0 },
            dst: Sub {
                aspect: 1,
                mip: dst_mip,
                layer: 0,
                count: 1,
            },
            dst_off: Off { x: 0, y: 0, z: 0 },
            extent: Ext {
                w: width,
                h: height,
                d: 1,
            },
        };
        unsafe {
            (self.fns.cmd_copy_image)(
                self.transfer_cmd,
                src,
                6,
                dst,
                7,
                1,
                &copy as *const Copy as *const u8,
            );
        }
    }

    // Block-compressed images only have their resident level. RGBA atlases
    // have storage for all levels, but a new atlas starts empty.
    fn last_lod(&self, color: bool) -> u32 {
        let slot = usize::from(!color);
        if self.sampled_format[slot] == 37
            && crate::gate::guard(crate::gate::ATLAS_MINIFY)
            && self
                .stream_sources
                .iter()
                .any(|s| s.sampled && s.color == color && s.shown.is_some())
        {
            self.sampled_mips[slot].saturating_sub(1)
        } else {
            0
        }
    }

    // The atlas is in GENERAL after publication. Read and write distinct
    // subresources, ordering every level before using it as a blit source.
    pub(super) fn filter_atlas(&self, color: bool) {
        let image = self.sampled_image(color).image;
        let (mut width, mut height) = self.sampled_size[usize::from(!color)];
        for level in 1..=self.last_lod(color) {
            let (w, h) = ((width / 2).max(1), (height / 2).max(1));
            self.blit_atlas(
                (image, 1, level - 1, width, height),
                (image, 1, level, w, h),
                1,
            );
            self.cmd_image_barrier(
                self.transfer_cmd,
                image,
                1,
                1,
                pass_sync::TRANSFER,
                pass_sync::TRANSFER,
                pass_sync::TRANSFER_WRITE,
                pass_sync::TRANSFER_READ | pass_sync::TRANSFER_WRITE,
            );
            (width, height) = (w, h);
        }
    }

    pub(super) fn blit_atlas(
        &self,
        (src, src_layout, src_mip, src_w, src_h): (Handle, i32, u32, u32, u32),
        (dst, dst_layout, dst_mip, dst_w, dst_h): (Handle, i32, u32, u32, u32),
        filter: u32,
    ) {
        #[repr(C)]
        #[derive(Clone, Copy)]
        struct Layers {
            aspect: u32,
            mip: u32,
            layer: u32,
            count: u32,
        }
        #[repr(C)]
        struct Offset {
            x: i32,
            y: i32,
            z: i32,
        }
        #[repr(C)]
        struct Blit {
            src_layers: Layers,
            src_off: [Offset; 2],
            dst_layers: Layers,
            dst_off: [Offset; 2],
        }
        let layers = Layers {
            aspect: 1,
            mip: 0,
            layer: 0,
            count: 1,
        };
        let blit = Blit {
            src_layers: Layers {
                mip: src_mip,
                ..layers
            },
            src_off: [
                Offset { x: 0, y: 0, z: 0 },
                Offset {
                    x: i32::try_from(src_w).unwrap_or(i32::MAX),
                    y: i32::try_from(src_h).unwrap_or(i32::MAX),
                    z: 1,
                },
            ],
            dst_layers: Layers {
                mip: dst_mip,
                ..layers
            },
            dst_off: [
                Offset { x: 0, y: 0, z: 0 },
                Offset {
                    x: i32::try_from(dst_w).unwrap_or(i32::MAX),
                    y: i32::try_from(dst_h).unwrap_or(i32::MAX),
                    z: 1,
                },
            ],
        };
        unsafe {
            (self.fns.cmd_blit)(
                self.transfer_cmd,
                src,
                src_layout,
                dst,
                dst_layout,
                1,
                &blit as *const Blit as *const u8,
                filter,
            );
        }
    }
}

/// Number of columns and rows of strips, and the source mip used as level zero.
#[derive(Clone, Copy)]
pub(super) struct Layout {
    pub grid: [u32; 2],
    pub base: u32,
}

impl Layout {
    pub const DIRECT: Self = Self {
        grid: [1, 1],
        base: 0,
    };

    pub fn prepare(
        atlas: &crate::world::MaterialAtlas,
        limit: u32,
    ) -> Result<Option<(Self, UploadChain)>, String> {
        use crate::material_stream::downsample;
        let (w, h) = (atlas.width, atlas.height);
        if limit == 0 {
            return Err("invalid Vulkan maxImageDimension2D".into());
        }
        // Cooked blocks must retain the original block grid and mip bytes.
        if atlas.block_format != 0 && !atlas.block_mips.is_empty() {
            let index = atlas
                .block_mips
                .iter()
                .position(|m| m.width.max(m.height) <= limit)
                .ok_or_else(|| {
                    format!("no mip of {w}x{h} atlas fits maxImageDimension2D={limit}")
                })?;
            let base = u32::try_from(index).map_err(|_| "atlas mip index overflow")?;
            let mip = &atlas.block_mips[index];
            let chain = Chain {
                width: mip.width,
                height: mip.height,
                levels: atlas.block_mips[index..].to_vec(),
                format: i32::try_from(atlas.block_format).map_err(|_| "invalid block format")?,
            };
            return Ok(Some((
                Self {
                    base,
                    ..Self::DIRECT
                },
                chain.into(),
            )));
        }
        let texels = w as usize * h as usize;
        if texels == 0 || atlas.rgba.len() / 4 < texels {
            return Ok(None);
        }
        // Try every resolution in order. A smaller level may still need strips.
        let mut base = 0;
        let mut reduced: Option<MipLevel> = None;
        loop {
            let (width, height, pixels) = reduced
                .as_ref()
                .map_or((w, h, &atlas.rgba[..texels * 4]), |m| {
                    (m.width, m.height, m.rgba.as_slice())
                });
            if width.max(height) <= limit {
                let source = reduced.unwrap_or_else(|| MipLevel {
                    width, height,
                    rgba: if atlas.rgba.len() == texels * 4 {
                        atlas.rgba.clone()
                    } else {
                        atlas.rgba[..texels * 4].to_vec().into()
                    },
                });
                return Ok(Some((Self { base, ..Self::DIRECT }, UploadChain::rgba(source, [1, 1]))));
            }
            let columns = height.div_ceil(limit);
            let rows = width.div_ceil(limit);
            let grid = if width <= limit / columns {
                [columns, 1]
            } else if height <= limit / rows {
                [1, rows]
            } else {
                reduced = Some(downsample(width, height, pixels));
                base += 1;
                continue;
            };
            let layout = Self { grid, base };
            let source = reduced.unwrap_or_else(|| MipLevel { width, height, rgba: atlas.rgba.clone() });
            return Ok(Some((layout, UploadChain::rgba(source, grid))));
        }
    }
}

pub(super) struct UploadChain {
    pub width: u32,
    pub height: u32,
    pub format: i32,
    pub levels: Vec<UploadLevel>,
}

impl UploadChain {
    pub(super) fn refresh_source(&mut self, atlas: &crate::MaterialAtlas) {
        if self.format != 37 || atlas.block_format != 0 { return; }
        for level in &mut self.levels {
            let source = &mut level.source;
            if source.width != atlas.width || source.height != atlas.height || source.rgba.len() != atlas.rgba.len()
                || source.rgba.as_ptr() == atlas.rgba.as_ptr() { break; }
            source.rgba = atlas.rgba.clone();
        }
    }

    fn rgba(source: MipLevel, grid: [u32; 2]) -> Self {
        let width = source.width.div_ceil(grid[1]) * grid[0];
        let height = source.height.div_ceil(grid[0]) * grid[1];
        let mut level = UploadLevel { width, height, source, grid, parents: Vec::new() };
        let mut levels = Vec::new();
        // Keep only the small tail. Generate larger levels from the original
        // rows, including all intermediate rounding, whenever a page is due.
        while level.bytes() > 4 << 20 || (grid != [1, 1] && levels.is_empty()) {
            let mut parents = level.parents.clone();
            parents.push([level.width, level.height]);
            let next = UploadLevel {
                width: (level.width / 2).max(1),
                height: (level.height / 2).max(1),
                source: level.source.clone(),
                grid,
                parents,
            };
            levels.push(level);
            level = next;
        }
        let pixels = if level.parents.is_empty() && grid == [1, 1] {
            level.source.rgba
        } else {
            level.filtered().into()
        };
        let tail = Self::from(crate::material_stream::rgba_chain(level.width, level.height, pixels));
        levels.extend(tail.levels);
        Self { width, height, format: 37, levels }
    }
}

impl From<Chain> for UploadChain {
    fn from(chain: Chain) -> Self {
        Self {
            width: chain.width,
            height: chain.height,
            format: chain.format,
            levels: chain.levels.into_iter().map(|source| UploadLevel {
                width: source.width,
                height: source.height,
                source,
                parents: Vec::new(),
                grid: [1, 1],
            }).collect(),
        }
    }
}

pub(super) struct UploadLevel {
    pub width: u32,
    pub height: u32,
    source: MipLevel,
    parents: Vec<[u32; 2]>,
    grid: [u32; 2],
}

impl UploadLevel {
    pub fn bytes(&self) -> u64 {
        if self.grid == [1, 1] && self.parents.is_empty() {
            u64::try_from(self.source.rgba.len()).unwrap_or(u64::MAX)
        } else {
            u64::from(self.width) * u64::from(self.height) * 4
        }
    }

    fn fold_rows(&self, first: usize, dst: &mut [u8]) {
        let columns = self.grid[0] as usize;
        let strip = self.source.width.div_ceil(self.grid[1]) as usize * 4;
        let rows = self.source.height.div_ceil(self.grid[0]) as usize;
        let pitch = self.source.width as usize * 4;
        for (i, out) in dst.chunks_exact_mut(strip).enumerate() {
            let y = first + i / columns;
            let sy = (i % columns) * rows + y % rows;
            let x = y / rows * strip;
            let len = if sy < self.source.height as usize { strip.min(pitch.saturating_sub(x)) } else { 0 };
            if len > 0 {
                let start = sy * pitch + x;
                out[..len].copy_from_slice(&self.source.rgba[start..start + len]);
            }
            out[len..].fill(0);
        }
    }

    fn rows(&self, parents: &[[u32; 2]], first: usize, dst: &mut [u8], scratch: &mut [u8]) {
        let Some((&[w, h], rest)) = parents.split_last() else {
            self.fold_rows(first, dst);
            return;
        };
        let pitch = (w / 2).max(1) as usize * 4;
        let (pair, scratch) = scratch.split_at_mut(w as usize * 4 * h.min(2) as usize);
        for (i, out) in dst.chunks_exact_mut(pitch).enumerate() {
            self.rows(rest, (first + i) * 2, pair, scratch);
            crate::material_stream::filter_rows(w, pitch, pair, out);
        }
    }

    fn scratch(&self) -> Vec<u8> {
        vec![0; self.parents.iter().map(|[w, _]| *w as usize * 8).sum()]
    }

    fn filtered(&self) -> Vec<u8> {
        let pitch = self.width as usize * 4;
        let mut pixels = vec![0; pitch * self.height as usize];
        let workers = std::thread::available_parallelism().map_or(1, |n| n.get().min(4));
        let rows = (self.height as usize).div_ceil(workers);
        std::thread::scope(|scope| {
            for (i, chunk) in pixels.chunks_mut(rows * pitch).enumerate() {
                scope.spawn(move || self.rows(&self.parents, i * rows, chunk, &mut self.scratch()));
            }
        });
        pixels
    }

    pub fn upload(&self, mut write: impl FnMut(&[u8]) -> Result<(), String>) -> Result<(), String> {
        if self.grid == [1, 1] && self.parents.is_empty() {
            return write(&self.source.rgba);
        }
        let pitch = self.width as usize * 4;
        let height = self.height as usize;
        let rows = ((4 << 20) / pitch).clamp(1, height);
        let mut buffer = vec![0; pitch * rows];
        let mut scratch = self.scratch();
        for first in (0..height).step_by(rows) {
            let chunk = &mut buffer[..pitch * rows.min(height - first)];
            self.rows(&self.parents, first, chunk, &mut scratch);
            write(chunk)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::Layout;
    use crate::material_stream::MipLevel;
    use crate::world::MaterialAtlas;

    #[test]
    fn large_mips_reupload_the_same_bytes_without_retaining_the_filtered_images() {
        for (w,h,limit) in [(2051, 2053, 4096), (1024, 4101, 4096), (4101, 1024, 4096)] {
            let pixels = (0..w*h*4).map(|i| (i % 239) as u8).collect();
            let atlas = MaterialAtlas::from_rgba(w, h, pixels);
            let (_, chain) = Layout::prepare(&atlas, limit).unwrap().unwrap();
            let base = uploaded(&chain.levels[0]);
            let reference = crate::material_stream::mip_chain(chain.width, chain.height, &base).unwrap();
            assert_eq!(chain.levels.len(), reference.levels.len());
            for (level, expected) in chain.levels.iter().zip(reference.levels) {
                assert_eq!(uploaded(level), *expected.rgba);
                if level.bytes() > 4 << 20 {
                    assert!(std::ptr::eq(level.source.rgba.as_slice(), atlas.rgba.as_slice()));
                    assert_eq!(uploaded(level), *expected.rgba);
                }
            }
        }
    }

    fn uploaded(level: &super::UploadLevel) -> Vec<u8> {
        let mut pixels = Vec::new();
        level.upload(|chunk| {
            pixels.extend_from_slice(chunk);
            Ok(())
        }).unwrap();
        assert_eq!(u64::try_from(pixels.len()), Ok(level.bytes()));
        pixels
    }

    #[test]
    fn strips_preserve_every_texel_including_partial_edges() {
        for (w, h, expected) in [
            (2, 5, [1, 2, 7, 8, 3, 4, 9, 10, 5, 6, 0, 0]),
            (5, 2, [1, 2, 3, 6, 7, 8, 4, 5, 0, 9, 10, 0]),
        ] {
            let pixels = (1..=10).flat_map(|v| [v; 4]).collect();
            let atlas = MaterialAtlas::from_rgba(w, h, pixels);
            let (_, chain) = Layout::prepare(&atlas, 4).unwrap().unwrap();
            let expected = expected.map(|v| [v; 4]).concat();
            let reference = crate::material_stream::mip_chain(chain.width, chain.height, &expected).unwrap();
            assert_eq!(chain.levels.len(), reference.levels.len());
            for (level, expected) in chain.levels.iter().zip(reference.levels) {
                assert_eq!(uploaded(level), *expected.rgba);
            }
            assert!(chain.levels.iter().all(|m| m.width.max(m.height) <= 4));
        }
    }

    #[test]
    fn tall_atlas_upload_preserves_the_last_partial_row_without_a_second_base_image() {
        let mut pixels = vec![23; 512 * 2049 * 4];
        pixels[1024 * 512 * 4..1025 * 512 * 4].fill(87);
        let atlas = MaterialAtlas::from_rgba(512, 2049, pixels);
        let (_, chain) = Layout::prepare(&atlas, 2048).unwrap().unwrap();
        let base = &chain.levels[0];
        assert!(std::ptr::eq(base.source.rgba.as_slice(), atlas.rgba.as_slice()));
        let staged = uploaded(base);
        assert_eq!(&staged[1024 * 4096..], [vec![87; 2048], vec![0; 2048]].concat());
    }

    #[test]
    fn a_reduced_atlas_still_uses_strips_before_losing_more_detail() {
        let atlas = MaterialAtlas::from_rgba(4, 16, vec![171; 4 * 16 * 4]);
        let (layout, chain) = Layout::prepare(&atlas, 4).unwrap().unwrap();
        assert_eq!(layout.base, 1);
        assert_eq!((chain.width, chain.height), (4, 4));
        assert_eq!(uploaded(&chain.levels[0]), vec![171; 4 * 4 * 4]);
    }

    #[test]
    fn cooked_atlas_uses_the_finest_supported_blocks() {
        let mut atlas = MaterialAtlas {
            width: 16,
            height: 8,
            block_format: 146,
            ..Default::default()
        };
        for width in [16, 8, 4] {
            atlas.block_mips.push(MipLevel {
                width,
                height: width / 2,
                rgba: vec![42; (width / 4 * (width / 2).div_ceil(4) * 16) as usize].into(),
            });
        }
        let (layout, chain) = Layout::prepare(&atlas, 8).unwrap().unwrap();
        assert_eq!(layout.base, 1);
        assert_eq!((chain.width, chain.height), (8, 4));
        assert_eq!(uploaded(&chain.levels[0]), *atlas.block_mips[1].rgba);
        assert!(Layout::prepare(&atlas, 3).is_err());
    }
}

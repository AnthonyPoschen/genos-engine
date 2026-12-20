use super::{check, pass_sync, Gpu, Handle};
use std::ffi::c_void;

const MODE_BYTES: usize = 24;
pub(super) const MODE_SIZE: u64 = MODE_BYTES as u64;

impl Gpu {
    pub(super) fn write_atlas_mode(&self) -> Result<(), String> {
        let words = [
            self.atlas_linear,
            self.atlas_lod[0],
            self.atlas_lod[1],
            self.last_lod(true),
            self.last_lod(false),
            self.materials.anisotropy.taps(),
        ];
        let mut bytes = [0; MODE_BYTES];
        for (dst, word) in bytes.chunks_exact_mut(4).zip(words) {
            dst.copy_from_slice(&word.to_le_bytes());
        }
        self.write_buffer(&self.atlas_mode, &bytes)
    }

    pub(super) fn make_sampler(&self) -> Result<Handle, String> {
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
            mag: 0,
            min: 0,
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

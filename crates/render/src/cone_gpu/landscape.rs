fn landscape_address(bytes: u64) -> u32 {
    let Ok(word) = u32::try_from(bytes / 4) else {
        unreachable!("landscape exceeds the device address range")
    };
    word
}

#[derive(Clone, Copy, Default)]
struct DistantLandscape {
    anchor: [f32; 3],
    key: u64,
    selected_at: [f32; 3],
    offset: u64,
    size: u64,
    samples: u32,
    reused: bool,
}

impl DistantLandscape {
    fn capture(
        world: &World,
        eye: [f32; 3],
        resident: Option<Self>,
    ) -> (Self, Option<crate::cone_field::GroundRaster>) {
        if world.landscape.is_empty() || !crate::gate::guard(crate::gate::LANDSCAPE_DISTANT) {
            return (Self::default(), None);
        }
        let previous = resident.filter(|old| {
            old.key == crate::cone_field::geometry_key(world, None, Some(old.anchor))
        });
        if let Some(old) = previous {
            if (0..3).all(|i| (eye[i] - old.selected_at[i]).abs() <= 16.) {
                return (
                    Self {
                        reused: true,
                        ..old
                    },
                    None,
                );
            }
        }
        let anchor = crate::cone_field::GroundRaster::roof_anchor(world, eye);
        if let Some(old) = previous {
            if (0..3).all(|i| (anchor[i] - old.anchor[i]).abs() <= 16.) {
                return (
                    Self {
                        reused: true,
                        selected_at: eye,
                        ..old
                    },
                    None,
                );
            }
        }
        (
            Self {
                anchor,
                selected_at: eye,
                key: crate::cone_field::geometry_key(world, None, Some(anchor)),
                ..Self::default()
            },
            Some(crate::cone_field::GroundRaster::distant(world, anchor)),
        )
    }
}

impl ConeBuilt {
    fn with_distant(
        mut self,
        (mut field, raster): (DistantLandscape, Option<crate::cone_field::GroundRaster>),
    ) -> Self {
        let bytes = &mut self.bytes[3];
        field.offset = bytes.len() as u64;
        if let Some(grid) = raster {
            field.samples = grid.resolve().append_visibility(bytes);
            field.size = bytes.len() as u64 - field.offset;
        }
        if field.samples != 0 {
            let slot = self.directory + 4;
            let base = landscape_address(field.offset);
            bytes[slot..slot + 4].copy_from_slice(&base.to_le_bytes());
            use std::fmt::Write as _;
            let _ = write!(
                self.report,
                ", {} distant samples ({} bytes, paths reused {}, anchor {:?})",
                field.samples, field.size, field.reused, field.anchor
            );
        }
        self.dispatch.distant = field;
        self
    }
}

impl Gpu {
    fn copy_distant_paths(&self, field: DistantLandscape) {
        if !self.cone.next.is_empty() && field.reused && field.size != 0 {
            self.memory_barrier(0x800 | 0x1000, 0x1000, 0x40 | 0x1000, 0x800);
            let region = [self.cone.dispatch.distant.offset, field.offset, field.size];
            unsafe {
                (self.fns.cmd_copy_buffer)(
                    self.cmd,
                    self.cone.coarse.buffer,
                    self.cone.next[3].buffer,
                    1,
                    region.as_ptr().cast(),
                );
            }
        }
    }
}

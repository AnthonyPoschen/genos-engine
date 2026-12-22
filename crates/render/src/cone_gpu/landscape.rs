fn landscape_address(bytes: u64) -> u32 {
    let Ok(word) = u32::try_from(bytes / 4) else {
        unreachable!("landscape exceeds the device address range")
    };
    word
}

#[derive(Clone, Copy)]
struct LandscapeRegion {
    anchor: [f32; 3],
    offset: u64,
    size: u64,
    samples: u32,
    reused: bool,
}

#[derive(Default, Clone)]
struct DistantLandscape {
    regions: Vec<LandscapeRegion>,
    candidates: Vec<[f32; 3]>,
    budget: u64,
    directory: u64,
    selected_at: [f32; 3],
    roofs: std::sync::Arc<[(crate::Bounds, f32)]>,
    key: u64,
}

impl DistantLandscape {
    fn capture(
        world: &World,
        eye: [f32; 3],
        budget: u64,
        resident: Option<&Self>,
    ) -> Self {
        use crate::cone_field::{geometry_key, GroundRaster};
        let mut field = Self {
            budget,
            selected_at: eye,
            ..Self::default()
        };
        if budget == 0
            || world.landscape.is_empty()
            || !crate::gate::guard(crate::gate::LANDSCAPE_DISTANT)
        {
            return field;
        }
        let previous = resident.filter(|old| {
            old.budget == budget && old.key == geometry_key(world, None, &old.candidates)
        });
        if let Some(old) = previous {
            if (0..3).all(|i| (eye[i] - old.selected_at[i]).abs() <= 16.) {
                field = old.clone();
                for region in &mut field.regions {
                    region.reused = true;
                }
                return field;
            }
        }
        let limit = usize::try_from(budget / (7 * 256 * 256 * 4)).unwrap_or(0);
        // Only scores and anchor positions depend on the camera. Retain
        // the expensive triangle areas while the caster geometry matches.
        field.roofs = previous.map_or_else(
            || GroundRaster::roofs(world).into(),
            |old| std::sync::Arc::clone(&old.roofs),
        );
        let anchors = GroundRaster::roof_anchors(&field.roofs, eye, limit);
        for anchor in anchors {
            if let Some(region) = previous.and_then(|old| {
                old.regions
                    .iter()
                    .find(|r| (0..3).all(|i| (anchor[i] - r.anchor[i]).abs() <= 32.))
            }) {
                field.regions.push(LandscapeRegion {
                    reused: true,
                    ..*region
                });
            } else {
                field.regions.push(LandscapeRegion {
                    anchor,
                    offset: 0,
                    samples: 0,
                    size: 0,
                    reused: false,
                });
            }
        }
        field.candidates = field.regions.iter().map(|r| r.anchor).collect();
        field.key = geometry_key(world, None, &field.candidates);
        field
    }

    fn table(&self) -> Vec<u8> {
        let mut words = vec![u32::try_from(self.regions.len()).unwrap_or(0)];
        words.extend(
            self.regions
                .iter()
                .map(|region| landscape_address(region.offset)),
        );
        cone_bytes(&words)
    }

    fn gap(&self, size: u64) -> Option<u64> {
        let mut blocks: Vec<_> = self
            .regions
            .iter()
            .filter(|r| r.size != 0)
            .map(|r| (r.offset, r.size))
            .collect();
        blocks.sort_unstable();
        let mut start = 4;
        for (at, len) in blocks {
            if start + size <= at {
                return Some(start);
            }
            start = at + len;
        }
        (start + size <= self.budget).then_some(start)
    }
}

impl ConeBuilt {
    fn with_distant(mut self, mut field: DistantLandscape, input: &crate::cone_field::GroundSnapshot) -> Self {
        use std::fmt::Write as _;
        for i in 0..field.regions.len() {
            if field.regions[i].reused {
                continue;
            }
            let grid = input.resolve(field.regions[i].anchor, true);
            let mut data = Vec::new();
            let samples = grid.append_visibility(&mut data);
            if samples == 0 {
                continue;
            }
            let Ok(size) = u64::try_from(data.len()) else { continue };
            // The list is in approach priority order. Only displace a lower
            // priority region, and only when this surface set fits at all.
            if size + 4 > field.budget {
                continue;
            }
            let mut gap = field.gap(size);
            let mut displaced = Vec::new();
            for j in (i + 1..field.regions.len()).rev() {
                if gap.is_some() {
                    break;
                }
                if field.regions[j].reused {
                    displaced.push((j, field.regions[j].size));
                    field.regions[j].size = 0;
                    gap = field.gap(size);
                }
            }
            if let Some(offset) = gap {
                let region = &mut field.regions[i];
                region.offset = offset;
                region.size = size;
                region.samples = samples;
                // The compute passes initialize all links and radiance.
                data.truncate(data.len() - samples as usize * (8 + 64) * 4);
                self.uploads.push((offset, data));
            } else {
                for (j, original) in displaced {
                    field.regions[j].size = original;
                }
            }
        }
        field.regions.retain(|r| r.size != 0);
        let bytes = &mut self.bytes[3];
        field.directory = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        bytes[self.directory + 4..self.directory + 8]
            .copy_from_slice(&landscape_address(field.directory).to_le_bytes());
        bytes.extend(field.table());
        let used: u64 = field.regions.iter().map(|r| r.size).sum();
        let reused = field.regions.iter().filter(|r| r.reused).count();
        let _ = write!(
            self.report,
            ", {} cached regions, {reused} reused regions, {used} of {} landscape cache bytes",
            field.regions.len(),
            field.budget
        );
        self.dispatch.distant = field;
        self
    }
}

impl Gpu {
    fn prepare_landscape(&mut self, next: &DistantLandscape) -> Result<(), String> {
        let wanted = if next.regions.is_empty() {
            0
        } else {
            next.budget
        };
        if self.cone.landscape_capacity != wanted {
            self.idle_device();
            let mut old = std::mem::replace(&mut self.cone.landscape, Buffer::empty());
            self.destroy_buffer(&mut old);
            if wanted != 0 {
                self.cone.landscape = self.make_buffer_queues(
                    wanted,
                    0x20 | 0x2,
                    Memory::Device,
                    &self.light_families(),
                )?;
            }
            self.cone.landscape_capacity = wanted;
            if self.lighting.ready {
                self.write_lighting_sets()?;
            }
        }
        let old = &mut self.cone.dispatch.distant;
        let count = old.regions.len();
        old.regions.retain(|r| {
            next.regions
                .iter()
                .any(|n| n.reused && r.offset == n.offset)
        });
        self.cone.retire_regions = count != old.regions.len();
        Ok(())
    }

    fn retire_landscape(&mut self) -> Result<(), String> {
        if self.cone.retire_regions {
            let old = &self.cone.dispatch.distant;
            self.memory_barrier(0x800, 0x1000, 0x20 | 0x40, 0x1000);
            self.write_device(
                self.cmd,
                self.cone.coarse.buffer,
                old.directory,
                &old.table(),
            )?;
            self.memory_barrier(0x1000, 0x800, 0x1000, 0x20 | 0x40);
            self.cone.retire_regions = false;
        }
        Ok(())
    }
}

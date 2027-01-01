use super::{Buffer, Gpu, Memory};

impl Gpu {
    /// Bring the resident mesh field up to `live`. Same layout (only poses, albedo or
    /// emission changed): the changed records are marked for the next frame, no wait.
    /// A new layout repacks everything; only growing the buffer waits for the device.
    pub(super) fn sync_fields(
        &mut self,
        key: u64,
        live: &[&crate::mesh_field::FieldInstance],
        landscape: crate::landscape::Landscape<'_>,
    ) -> Result<(), String> {
        let timed = self.profile.is_some()
            || self.gpu_times.as_ref().is_some_and(|t| t.print && t.every == 1);
        let start = timed.then(std::time::Instant::now);
        let elapsed = || start.map_or(0, |t| t.elapsed().as_micros());
        self.cone.voxel_inputs = key;
        let (key, geometry) = self.instance_trees.keys(landscape, key);
        let keys = elapsed();
        let report = |gpu: &mut Self, mode: &str, parts: u128| {
            if timed {
                let update = elapsed().saturating_sub(keys + parts);
                let row = format!(
                    "FIELD_US mode={mode} live={} casters={} checked={} changed={} keys={keys} parts={parts} update={update}",
                    live.len(), landscape.caster_count(), gpu.instance_trees.checked_count(), gpu.instance_trees.changed_count()
                );
                if let Some(profile) = &mut gpu.profile {
                    profile.push_str(&row);
                    profile.push('\n');
                } else {
                    eprintln!("{row}");
                }
            }
        };
        if key == self.mesh_field_key {
            report(self, "reuse", 0);
            return Ok(());
        }
        // Patches can retire an instance or move its triangle tree even
        // when the buffer allocation survives. Never reuse those addresses.
        self.cone.clear_sun_blockers = true;
        let mut parts = crate::mesh_field::field_parts(live, false);
        let packing = elapsed().saturating_sub(keys);
        // A field-free preview only needs a zero instance count and no landscape
        // pointer. Keep the resident layout so returning restores just the header.
        if self.preview_materials && live.is_empty() && geometry == 0 && self.landscape_layout.0 != 0 {
            self.mark_field(0, &crate::mesh_field::words_bytes(&parts.head));
            self.mesh_field_key = key;
            report(self, "preview", packing);
            return Ok(());
        }
        let layout = parts.layout ^ geometry;
        let tail_at = parts.head.len() + parts.data_len;
        if geometry != 0 {
            parts.head[4] = u32::try_from(tail_at + parts.emission.len())
                .map_err(|_| "mesh field exceeds the device address range")?;
        }
        let repack = layout != self.mesh_field_layout;
        if !repack {
            let mut trees = std::mem::take(&mut self.instance_trees);
            let start = tail_at + parts.emission.len();
            trees.update(landscape, geometry, false, |at, data| {
                self.mark_field((start + at) * 4, &crate::mesh_field::words_bytes(data));
            });
            self.instance_trees = trees;
            self.mark_field(0, &crate::mesh_field::words_bytes(&parts.head));
            self.mark_field(tail_at * 4, &crate::mesh_field::words_bytes(&parts.emission));
            self.mesh_field_key = key;
            report(self, "patch", packing);
            return Ok(());
        }
        let mut words = parts.head;
        words.extend(crate::mesh_field::field_parts(live, true).data);
        words.extend(parts.emission);
        let start = words.len();
        let capacity = self.instance_trees.update(landscape, geometry, true, |at, data| {
            words.resize(words.len().max(start + at + data.len()), 0);
            words[start + at..start + at + data.len()].copy_from_slice(data);
        });
        words.resize(start + capacity, 0);
        let bytes = crate::mesh_field::words_bytes(&words);
        let trees = self.instance_trees.triangles.iter().map(|t| std::mem::size_of_val(t.words()));
        let size = bytes.len() + trees.sum::<usize>();
        if size as u64 > self.mesh_field_cap {
            // The old buffer may be in use by frames in flight.
            self.idle_device();
            let share = self.light_families();
            // Leave room for small edits without doubling large landscapes.
            let required = size as u64;
            let spare = (required / 8).min(16 << 20) & !3;
            let cap = required.saturating_add(spare).min(u64::from(self.max_storage_range)).max(required);
            let mut old = std::mem::replace(&mut self.mesh_field, Buffer::empty());
            self.destroy_buffer(&mut old);
            self.mesh_field = self.make_buffer_queues(cap, 0x20 | 0x2, Memory::Device, &share)?;
            self.mesh_field_cap = cap;
            self.write_raster_sets()?;
            if self.lighting.ready {
                self.write_lighting_sets()?;
            }
            self.mesh_field_shadow.clear();
            self.landscape_layout = (0, 0, 0);
        }
        if self.landscape_layout != (geometry, bytes.len(), size) {
            self.landscape_pending.clone_from(&self.instance_trees.triangles);
            self.landscape_layout = (geometry, bytes.len(), size);
        }
        self.mark_field(0, &bytes);
        self.mesh_field_shadow.truncate(bytes.len());
        self.mesh_field_layout = layout;
        self.mesh_field_key = key;
        report(self, "repack", packing);
        Ok(())
    }

    /// Put `bytes` at `at` in the field's shadow and mark the 128-byte records that
    /// changed for the next frame.
    fn mark_field(&mut self, at: usize, bytes: &[u8]) {
        const BLOCK: usize = 128;
        let end = at + bytes.len();
        if self.mesh_field_shadow.len() < end {
            self.mesh_field_shadow.resize(end, 0);
            self.mesh_field_dirty.push((at, end));
            self.mesh_field_shadow[at..end].copy_from_slice(bytes);
            return;
        }
        let mut b = at;
        while b < end {
            let e = (b + BLOCK).min(end);
            if self.mesh_field_shadow[b..e] != bytes[b - at..e - at] {
                self.mesh_field_shadow[b..e].copy_from_slice(&bytes[b - at..e - at]);
                match self.mesh_field_dirty.last_mut() {
                    Some((_, stop)) if *stop == b => *stop = e,
                    _ => self.mesh_field_dirty.push((b, e)),
                }
            }
            b = e;
        }
    }

}

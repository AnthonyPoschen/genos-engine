fn cone_bytes(words: &[u32]) -> Vec<u8> {
    words.iter().flat_map(|w| w.to_le_bytes()).collect()
}

/// Append the fine and total counts, then one linear voxel index per
/// light invocation. Fine masks are visited in record order so the shader
/// can use its invocation number as the record index. Aprons have their own
/// copy pass. A coarse voxel without a seat never receives light.
fn cone_light_indices(field: &crate::cone_field::ConeField, headers: &mut Vec<u8>) -> u64 {
    use crate::cone_field::{BRICK, FINE_HEADER, FINE_RECORD, PADDED};

    let first = headers.len();
    headers.reserve(8 + field.voxels * 4);
    let records = field.fine_voxels.len() / FINE_RECORD;
    headers.extend(u32::try_from(records).unwrap_or(u32::MAX).to_le_bytes());
    headers.extend(0_u32.to_le_bytes());
    let mut offset = 0_u32;
    for header in field.fine_bricks.chunks_exact(FINE_HEADER) {
        for &mask in &header[1..17] {
            let mut bits = mask;
            while bits != 0 {
                headers.extend((offset + bits.trailing_zeros()).to_le_bytes());
                bits &= bits - 1;
            }
            offset += u32::BITS;
        }
    }
    debug_assert_eq!(headers.len() - first, 8 + records * 4);
    let side = usize::try_from(PADDED).unwrap_or(1);
    let inner = usize::try_from(BRICK).unwrap_or(0);
    offset = 0;
    for brick in field.coarse_seats.chunks_exact(side.pow(3)) {
        for z in 1..=inner {
            for y in 1..=inner {
                let start = (z * side + y) * side + 1;
                for &seat in &brick[start..start + inner] {
                    if seat & 0x8000_0000 != 0 {
                        headers.extend(offset.to_le_bytes());
                    }
                    offset += 1;
                }
            }
        }
    }
    let count = u32::try_from((headers.len() - first - 8) / 4).unwrap_or(u32::MAX);
    headers[first + 4..first + 8].copy_from_slice(&count.to_le_bytes());
    u64::from(count)
}

type BrickRecords = std::collections::HashMap<[i32; 4], (u64, crate::cone_field::PackedBrick)>;

#[derive(Default)]
struct BrickUpload {
    records: std::sync::Arc<BrickRecords>,
    copies: Vec<BufferCopy>,
    reused: usize,
    bytes: usize,
}

impl BrickUpload {
    fn pack(
        field: &crate::cone_field::ConeField,
        bricks: Vec<crate::cone_field::PackedBrick>,
        headers: &mut Vec<u8>,
        resident: Option<&BrickRecords>,
    ) -> Self {
        let first = headers.len();
        let volume = usize::try_from(crate::cone_field::PADDED.pow(3)).unwrap_or(0);
        headers.reserve(field.occupancy.len() * 4);
        for &occupied in &field.occupancy {
            headers.extend(u32::from(occupied != 0).to_le_bytes());
        }
        let mut upload = Self::default();
        let mut records = BrickRecords::with_capacity(bricks.len());
        let mut unchanged = Vec::new();
        for (slot, (origin, brick)) in field.coarse_origins.iter().copied().zip(bricks).enumerate() {
            if brick.is_empty() {
                continue;
            }
            let index = first + slot * volume * 4;
            if let Some((src, _)) = resident.and_then(|old| old.get(&origin)).filter(|(_, old)| old == &brick) {
                unchanged.push((index, origin, brick, *src));
                continue;
            }
            let start = u64::try_from(headers.len()).unwrap_or(u64::MAX);
            for (offset, words) in &brick {
                let address = landscape_address(u64::try_from(headers.len()).unwrap_or(u64::MAX));
                let at = index + offset * 4;
                headers[at..at + 4].copy_from_slice(&address.to_le_bytes());
                for word in words {
                    headers.extend(word.to_le_bytes());
                }
            }
            records.insert(origin, (start, brick));
        }
        // The unchanged payload follows all host writes. Only copy the read-only
        // expansion source. The live atlas holds last frame's light and sun shares.
        for (index, origin, brick, src) in unchanged {
            let dst = u64::try_from(headers.len() + upload.bytes).unwrap_or(u64::MAX);
            for (offset, _) in &brick {
                let at = index + offset * 4;
                let address = landscape_address(u64::try_from(headers.len() + upload.bytes).unwrap_or(u64::MAX));
                headers[at..at + 4].copy_from_slice(&address.to_le_bytes());
                upload.bytes += CONE_COARSE_VOXEL_WORDS * 4;
            }
            let size = u64::try_from(brick.len() * CONE_COARSE_VOXEL_WORDS * 4).unwrap_or(u64::MAX);
            if let Some(last) = upload.copies.last_mut().filter(|last| last.src + last.size == src) {
                last.size += size;
            } else {
                upload.copies.push(BufferCopy { src, dst, size });
            }
            upload.reused += 1;
            records.insert(origin, (dst, brick));
        }
        upload.records = std::sync::Arc::new(records);
        upload
    }
}

impl Gpu {
    fn copy_resident_bricks(&mut self) {
        let copies = std::mem::take(&mut self.cone.next_dispatch.bricks.copies);
        if copies.is_empty() { return; }
        self.memory_barrier(0x1000, 0x1000, 0x1000, 0x800);
        // SAFETY: Both buffers have transfer usage and live through this flight.
        // The packed source and destination records are disjoint aligned ranges.
        unsafe {
            (self.fns.cmd_copy_buffer)(
                self.cmd,
                self.cone.fine.buffer,
                self.cone.next[1].buffer,
                u32::try_from(copies.len()).unwrap_or(0),
                copies.as_ptr().cast(),
            );
        }
    }
}

/// The table, fine headers and light indices, fine records, and coarse voxels.
fn cone_field_bytes(
    field: &crate::cone_field::ConeField,
    packed: Option<Vec<crate::cone_field::PackedBrick>>,
    previous: Option<&BrickRecords>,
) -> ([Vec<u8>; 4], ConeFieldDispatch) {
    let mut table: Vec<u32> = vec![field.atlas[0], field.atlas[1], field.atlas[2], field.coarse_bricks];
    for level in &field.levels {
        table.extend(level.origin.map(|v| u32::from_ne_bytes(v.to_ne_bytes())));
        table.push(level.offset);
        table.extend(level.dims);
        table.push(level.pages_x);
    }
    for level in &field.levels {
        table.extend(level.clip.map(|v| u32::from_ne_bytes(v.to_ne_bytes())));
    }
    // info: where the brick origins start in `table`, and the brick counts.
    let entries = u32::try_from(field.table.len()).unwrap_or(u32::MAX);
    let fine_count = u32::try_from(field.fine_origins.len()).unwrap_or(u32::MAX);
    let coarse_count = u32::try_from(field.coarse_origins.len()).unwrap_or(u32::MAX);
    table.extend([entries, entries + 4 * fine_count, fine_count, coarse_count]);
    table.extend_from_slice(&field.table);
    for origin in field.fine_origins.iter().chain(&field.coarse_origins) {
        table.extend(origin.map(|v| u32::from_ne_bytes(v.to_ne_bytes())));
    }
    let cells = field.occupancy.len();
    let w = CONE_COARSE_VOXEL_WORDS;
    let mut coarse = vec![0u8; cells * w * 4];
    let mut headers = cone_bytes(&field.fine_bricks);
    let light_voxels = cone_light_indices(field, &mut headers);
    let mut dispatch = ConeFieldDispatch {
        light_voxels,
        coarse_bricks: u64::from(coarse_count),
        ..Default::default()
    };
    if let Some(bricks) = packed {
        dispatch.expand = Some((landscape_address(u64::try_from(headers.len()).unwrap_or(u64::MAX)), landscape_address(u64::try_from(coarse.len()).unwrap_or(u64::MAX))));
        dispatch.bricks = BrickUpload::pack(field, bricks, &mut headers, previous);
    } else {
        write_coarse(field, &mut coarse);
    }
    ([cone_bytes(&table), headers, cone_bytes(&field.fine_voxels), coarse], dispatch)
}

fn write_coarse(field: &crate::cone_field::ConeField, coarse: &mut [u8]) {
    let w = CONE_COARSE_VOXEL_WORDS;
    let cells = field.occupancy.len();
    for i in 0..cells {
        let mut record = [0u32; CONE_COARSE_VOXEL_WORDS];
        for d in 0..7 {
            let f = &field.faces[d][i * 4..i * 4 + 4];
            record[2 * d] = u32::from(f[0]) | (u32::from(f[1]) << 16);
            record[2 * d + 1] = u32::from(f[2]) | (u32::from(f[3]) << 16);
        }
        record[14] = crate::cone_field::face_mask(&record) | u32::from(field.occupancy[i] != 0);
        record[15] = field.coarse_seats[i];
        let a = &field.coarse_albedo[i * 3..i * 3 + 3];
        record[16] = u32::from(a[0]) | (u32::from(a[1]) << 16);
        record[17] = u32::from(a[2]);
        let f = &field.coarse_planes[i * 6..i * 6 + 6];
        for k in 0..3 {
            record[18 + k] = u32::from(f[2 * k]) | (u32::from(f[2 * k + 1]) << 16);
        }
        let f = &field.coarse_fronts[i * 6..i * 6 + 6];
        for k in 0..3 {
            record[23 + k] = u32::from(f[2 * k]) | (u32::from(f[2 * k + 1]) << 16);
        }
        let destination = &mut coarse[i*w*4..(i+1)*w*4];
        for (dst,word) in destination.chunks_exact_mut(4).zip(record) {
            dst.copy_from_slice(&word.to_le_bytes());
        }
    }
}

/// The field for a scene around the eye, built off the frame thread: its
/// surfaces, the fine levels in clip volumes about `eye`. The lamps are not
/// in it; they are written each frame.
/// Seconds a solid stays a mover after it last moved.
const CONE_MOVER_SECONDS: f32 = 2.0;

/// The scene without the solids `drop` names.
fn cone_without_solids(scene: &genos_scene::Scene, drop: &std::collections::BTreeSet<usize>) -> genos_scene::Scene {
    if drop.is_empty() {
        return scene.clone();
    }
    let walls = scene.walls().cloned().collect();
    let solids = scene.solids().cloned().enumerate().filter(|(i, _)| !drop.contains(i)).map(|(_, s)| s).collect();
    scene.replace_parts(walls, solids, scene.lights_cloned())
}

fn cone_build(scene: &genos_scene::Scene, gltf: Option<&crate::gltf_surface::GltfSurface>, eye: [f32; 3], fine: bool, ground: &crate::cone_field::Ground, previous: Option<&BrickRecords>) -> ConeBuilt {
    let started = std::time::Instant::now();
    // Private visibility reads the directory and surfaces after the atlas.
    // The first active draw expands only the atlas prefix.
    let terrain = ground.count() != 0;
    let (field, packed) = crate::cone_field::FieldVoxels::with_ground(scene, gltf, eye, fine, ground)
        .brick_for_upload(terrain);
    let (mut bytes, mut dispatch) = cone_field_bytes(&field, packed, previous);
    let directory = bytes[3].len();
    // Near and distant surface addresses followed by the six-bit mask of
    // face directions with any static sun shadow. Rebuilds start unmarked.
    const DIRECTORY_BYTES: usize = 12;
    bytes[3].extend([0; DIRECTORY_BYTES]);
    dispatch.surfaces = ground.append_visibility(&mut bytes[3]);
    if dispatch.surfaces != 0 {
        let base = landscape_address((directory + DIRECTORY_BYTES) as u64);
        bytes[3][directory..directory+4].copy_from_slice(&base.to_le_bytes());
    }
    let report = format!(
        "{} points, {} ground samples ({} below other surfaces), {} side samples, {} underside samples, {} visibility samples, {} voxels, {} fine bricks, {} fine records, {} coarse bricks, {} light voxels, {} MiB, {} brick table bytes, {} paged levels, built in {:.2} s",
        field.points,
        ground.count(),
        ground.lower_samples,
        ground.side_samples,
        ground.underside_samples,
        dispatch.surfaces,
        field.voxels,
        field.fine_bricks.len() / crate::cone_field::FINE_HEADER,
        field.fine_voxels.len() / crate::cone_field::FINE_RECORD,
        field.coarse_bricks,
        dispatch.light_voxels,
        (bytes.iter().map(Vec::len).sum::<usize>() + dispatch.bricks.bytes) >> 20,
        field.table.len() * 4,
        field.levels.iter().filter(|level| level.pages_x != 0).count(),
        started.elapsed().as_secs_f64()
    );
    let report = if dispatch.expand.is_some() {
        let transfer = bytes.iter().map(Vec::len).sum::<usize>() - directory;
        format!("{report}, {transfer} upload bytes, {} reused coarse bricks, {} device copy bytes",
            dispatch.bricks.reused, dispatch.bricks.bytes)
    } else { report };
    let mut clip = [0u32; 12];
    for (k, level) in field.levels.iter().take(3).enumerate() {
        for (a, &v) in level.clip.iter().enumerate() {
            clip[k * 4 + a] = v.cast_unsigned();
        }
    }
    ConeBuilt { bytes, directory, uploads: Vec::new(), report: if fine { report } else { format!("coarse levels only: {report}") }, fine, dispatch, clip }
}

/// A built field as the GPU takes it, packed on the build thread.
struct ConeBuilt {
    directory: usize,
    uploads: Vec<(u64, Vec<u8>)>,
    bytes: [Vec<u8>; 4],
    report: String,
    /// False for the coarse levels alone ([`cone_build`]).
    fine: bool,
    dispatch: ConeFieldDispatch,
    /// Clip boxes of the three fine clip levels (levels 2..5) as raw u32 words.
    clip: [u32; 12],
}

#[cfg(test)]
mod upload_tests {
    use super::{cone_field_bytes, u32_words, BrickUpload, CONE_COARSE_VOXEL_WORDS};
    use crate::cone_field::FieldVoxels;

    #[test]
    fn packed_upload_restores_every_coarse_word_including_occupancy_and_aprons() -> Result<(), String> {
        let room = genos_scene::load_str(include_str!("../../../../examples/stress/scenes/room.rhai"))?;
        let voxels = crate::cone_field::FieldVoxels::around_eye(&room, None, [0., 6., -10.], true);
        round_trip(&voxels, None)?;
        Ok(())
    }

    #[test]
    fn incremental_upload_matches_a_fresh_field_after_travel_and_edits() -> Result<(), String> {
        let mut previous = None;
        for step in [0, 1, 2, 0] {
            let mut voxels = FieldVoxels::default();
            for x in -5_i16 + step..=5 + step {
                for z in -3_i16..=3 {
                    if x == 0 && z == 0 && step == 1 { continue; }
                    let color = if x == 1 && z == -1 && step == 2 { [1., 0., 0.] } else { [0., 1., 0.] };
                    let at = [2.*f32::from(x), 0., 2.*f32::from(z)];
                    voxels.add_surface(at, [0., 1., 0.], 0.0625, color);
                }
            }
            previous = Some(round_trip(&voxels, previous.as_ref())?);
        }
        Ok(())
    }

    fn round_trip(
        voxels: &FieldVoxels,
        previous: Option<&(Vec<u8>, BrickUpload)>,
    ) -> Result<(Vec<u8>, BrickUpload), String> {
        let started = std::time::Instant::now();
        let field = voxels.brick();
        let (plain, direct) = cone_field_bytes(&field, None, None);
        let full_time = started.elapsed();
        let started = std::time::Instant::now();
        let (compact_field, bricks) = voxels.brick_for_upload(true);
        let (mut packed, compact) = cone_field_bytes(&compact_field, bricks, previous.map(|(_, old)| &*old.records));
        let build_time = started.elapsed();
        let upload = &compact.bricks;
        eprintln!("{} bricks, full {:?}, packed {:?}, {} bytes staged, {} bytes reused",
            compact.coarse_bricks, full_time, build_time, packed[1].len(), upload.bytes);
        if let Some((old, _)) = previous {
            assert!(upload.bytes > 0, "no shared data across travel");
            assert!(upload.reused < upload.records.len(), "no replacement for edited geometry");
            let end = packed[1].len() + upload.bytes;
            packed[1].resize(end, 0xcd);
            for copy in &upload.copies {
                let src = usize::try_from(copy.src).map_err(|e| e.to_string())?;
                let dst = usize::try_from(copy.dst).map_err(|e| e.to_string())?;
                let size = usize::try_from(copy.size).map_err(|e| e.to_string())?;
                packed[1][dst..dst+size].copy_from_slice(&old[src..src+size]);
            }
        }
        assert_eq!(direct.light_voxels, compact.light_voxels);
        assert_eq!(packed[0], plain[0]);
        assert_eq!(packed[2], plain[2]);
        assert!(packed[1].starts_with(&plain[1]));
        let (first, count) = compact.expand.ok_or("missing index")?;
        let words = u32_words(&packed[1]);
        assert_eq!(count as usize * 4, plain[3].len());
        assert_eq!(first as usize * 4, plain[1].len());
        assert!(packed[1].len() < plain[1].len() + plain[3].len());
        for (i, original) in u32_words(&plain[3]).chunks_exact(CONE_COARSE_VOXEL_WORDS).enumerate() {
            // Reconstruct what the shader sees, including signed back
            // blockers and apron copies retained across clip changes.
            for face in 0..6 {
                let area = (original[face * 2 + 1] >> 16) & 0x7fff;
                assert_eq!(original[14] & (2 << face) != 0, area != 0, "cell {i} face {face}");
            }
            let code = words[first as usize + i];
            if code <= 1 {
                let mut empty = [0; CONE_COARSE_VOXEL_WORDS];
                empty[14] = code;
                assert_eq!(original, empty, "empty or occupancy-only voxel {i}");
            } else {
                let start = code as usize;
                assert_eq!(original, &words[start..start + CONE_COARSE_VOXEL_WORDS], "surface voxel {i}");
            }
        }
        Ok((std::mem::take(&mut packed[1]), compact.bricks))
    }
}

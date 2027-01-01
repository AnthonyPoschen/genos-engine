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

/// The table, fine headers and light indices, fine records, and coarse voxels.
fn cone_field_bytes(field: &crate::cone_field::ConeField, pack: bool) -> ([Vec<u8>; 4], ConeFieldDispatch) {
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
    // Append a word per voxel to the light index buffer. Empty and halo
    // cells need only their occupancy word. Other cells point at their
    // exact 26-word record after the index. The resident atlas is unchanged.
    let start = headers.len();
    if pack {
        headers.resize(start + cells * 4, 0);
    }
    for i in 0..cells {
        let mut record = [0u32; CONE_COARSE_VOXEL_WORDS];
        for d in 0..7 {
            let f = &field.faces[d][i * 4..i * 4 + 4];
            record[2 * d] = u32::from(f[0]) | (u32::from(f[1]) << 16);
            record[2 * d + 1] = u32::from(f[2]) | (u32::from(f[3]) << 16);
        }
        record[14] = u32::from(field.occupancy[i] != 0);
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
        let destination = if pack {
            let mut code = record[14];
            if record[..14].iter().chain(&record[15..]).any(|&v| v != 0) {
                code = landscape_address(headers.len() as u64);
            }
            headers[start+i*4..start+(i+1)*4].copy_from_slice(&code.to_le_bytes());
            if code <= 1 {
                continue;
            }
            let at = headers.len();
            headers.resize(at + w * 4, 0);
            &mut headers[at..]
        } else {
            &mut coarse[i*w*4..(i+1)*w*4]
        };
        for (dst,word) in destination.chunks_exact_mut(4).zip(record) {
            dst.copy_from_slice(&word.to_le_bytes());
        }
    }
    let expand = pack.then(|| (landscape_address(start as u64), landscape_address(coarse.len() as u64)));
    let dispatch = ConeFieldDispatch { surfaces: 0, expand, distant: DistantLandscape::default(), light_voxels, coarse_bricks: u64::from(coarse_count) };
    ([cone_bytes(&table), headers, cone_bytes(&field.fine_voxels), coarse], dispatch)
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

fn cone_build(scene: &genos_scene::Scene, gltf: Option<&crate::gltf_surface::GltfSurface>, eye: [f32; 3], fine: bool, ground: &crate::cone_field::Ground) -> ConeBuilt {
    let started = std::time::Instant::now();
    let field = crate::cone_field::FieldVoxels::with_ground(scene, gltf, eye, fine, ground).brick();
    // Bound the extra header storage. Enclosures use the ordinary upload
    // because the private visibility solve can run before the first draw.
    let pack = ground.count() != 0 && !ground.needs_visibility()
        && (64_000..=2_000_000).contains(&field.occupancy.len());
    let (mut bytes, mut dispatch) = cone_field_bytes(&field, pack);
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
        bytes.iter().map(Vec::len).sum::<usize>() >> 20,
        field.table.len() * 4,
        field.levels.iter().filter(|level| level.pages_x != 0).count(),
        started.elapsed().as_secs_f64()
    );
    let report = if pack {
        let transfer = bytes.iter().map(Vec::len).sum::<usize>() - directory;
        format!("{report}, {transfer} upload bytes")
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
    use super::{cone_field_bytes, u32_words, CONE_COARSE_VOXEL_WORDS};

    #[test]
    fn packed_upload_restores_every_coarse_word_including_occupancy_and_aprons() -> Result<(), String> {
        let room = genos_scene::load_str(include_str!("../../../../examples/stress/scenes/room.rhai"))?;
        let field = crate::cone_field::FieldVoxels::around_eye(&room, None, [0., 6., -10.], true).brick();
        let (plain, direct) = cone_field_bytes(&field, false);
        let (packed, compact) = cone_field_bytes(&field, true);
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
        Ok(())
    }
}

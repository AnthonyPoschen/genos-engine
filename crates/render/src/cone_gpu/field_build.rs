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
fn cone_field_bytes(field: &crate::cone_field::ConeField) -> ([Vec<u8>; 4], ConeFieldDispatch) {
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
    let mut coarse = vec![0u32; cells * w];
    for i in 0..cells {
        for d in 0..7 {
            let f = &field.faces[d][i * 4..i * 4 + 4];
            coarse[i * w + 2 * d] = u32::from(f[0]) | (u32::from(f[1]) << 16);
            coarse[i * w + 2 * d + 1] = u32::from(f[2]) | (u32::from(f[3]) << 16);
        }
        coarse[i * w + 14] = u32::from(field.occupancy[i] != 0);
        coarse[i * w + 15] = field.coarse_seats[i];
        let a = &field.coarse_albedo[i * 3..i * 3 + 3];
        coarse[i * w + 16] = u32::from(a[0]) | (u32::from(a[1]) << 16);
        coarse[i * w + 17] = u32::from(a[2]);
        let f = &field.coarse_planes[i * 6..i * 6 + 6];
        for k in 0..3 {
            coarse[i * w + 18 + k] = u32::from(f[2 * k]) | (u32::from(f[2 * k + 1]) << 16);
        }
        let f = &field.coarse_fronts[i * 6..i * 6 + 6];
        for k in 0..3 {
            coarse[i * w + 23 + k] = u32::from(f[2 * k]) | (u32::from(f[2 * k + 1]) << 16);
        }
    }
    let mut headers = cone_bytes(&field.fine_bricks);
    let light_voxels = cone_light_indices(field, &mut headers);
    let dispatch = ConeFieldDispatch { surfaces: 0, distant: DistantLandscape::default(), light_voxels, coarse_bricks: u64::from(coarse_count) };
    ([cone_bytes(&table), headers, cone_bytes(&field.fine_voxels), cone_bytes(&coarse)], dispatch)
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
    let (mut bytes, mut dispatch) = cone_field_bytes(&field);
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

use super::{build_grid, push_f32, push_u32, Pack, MAX_LAMPS, MAX_OCCLUDERS, SCENE_CAPACITY, SCENE_TAIL};

// Bit 15 of a gathered lamp ID marks exact unit visibility in cone_lamp_word.glsl.
const _: () = assert!(MAX_LAMPS < (1 << 15));

/// Bytes matching the std430 scene block the shaders read (scene_data.glsl): the fixed
/// fields, then a tail of 16-byte words with the lamps (two words each), the occluders
/// (four each) and the grid words (four per tail word). Past [`SCENE_CAPACITY`] the
/// last lamps, occluders or grid cells are dropped, never written out of bounds.
pub fn scene_bytes(pack: &Pack) -> Vec<u8> {
    encode_scene(pack, Vec::new())
}

pub(crate) fn encode_scene(pack: &Pack, mut bytes: Vec<u8>) -> Vec<u8> {
    let tail_words =
        |lamps: usize, occs: usize, grid: usize| lamps * 2 + occs * 4 + grid.div_ceil(4);
    let projectors = if crate::gate::guard(crate::gate::PROJECTORS) {
        pack.projectors.iter().flatten().count()
    } else {
        0
    };
    let weather = pack.weather.as_deref().unwrap_or_default();
    let shadow_header = if weather.is_empty() { 0 } else { 64 };
    let flow = pack.cloud_flow.filter(|_| !weather.is_empty() && pack.clouds[3] == 0.);
    let tile = flow.map_or(&[][..], |_| super::cloud_noise::volume());
    let room = (SCENE_CAPACITY - SCENE_TAIL - weather.len() - shadow_header - tile.len()) / 16
        - projectors * 3 - pack.spotlights.len() * 2 - usize::from(pack.night_sky.is_some()) * 2;
    let mut lamp_count = pack.lamps.len().min(MAX_LAMPS);
    let mut occ_count = pack.occs.len().min(MAX_OCCLUDERS);
    let fallback;
    let mut grid = &pack.grid;
    if tail_words(lamp_count, occ_count, grid.words.len()) > room {
        // Over capacity: keep the lamps and occluders, drop the grid lists (every cell
        // empty), then trim the lists themselves if even that does not fit.
        fallback = build_grid(&[], &[], pack.eye, genos_scene::CAMERA_FAR);
        grid = &fallback;
        lamp_count = lamp_count.min(room / 4);
        occ_count = occ_count.min((room - lamp_count * 2) / 4);
    }
    let spots = &pack.spotlights[..pack.spotlights.partition_point(|(i, _)| *i < lamp_count)];
    let room_for_grid = (room - tail_words(lamp_count, occ_count, 0)) * 4 - grid.words.len();
    let beams = super::beams::beam_grid(pack, spots.len(), room_for_grid);
    let beam_table = if beams.is_empty() { 0 } else { u32::try_from(grid.words.len() + 1).unwrap_or(0) };
    let words = tail_words(lamp_count, occ_count, grid.words.len() + beams.len()) + spots.len() * 2;
    bytes.clear();
    bytes.reserve(SCENE_TAIL + (words + projectors * 3) * 16 + weather.len());
    let mut lamp_grid = grid.lamp;
    if projectors != 0 {
        lamp_grid[3] = f32::from_bits(u32::try_from(words * 4 + projectors).unwrap_or(0));
    }
    let lamps = u32::try_from(lamp_count).unwrap_or(0);
    let occluders = u32::try_from(occ_count).unwrap_or(0);
    push_u32(&mut bytes, lamps);
    push_u32(&mut bytes, occluders);
    push_u32(&mut bytes, u32::try_from(pack.objects.len()).unwrap_or(u32::MAX));
    push_u32(&mut bytes, 0);
    push_f32(&mut bytes, pack.eye[0]);
    push_f32(&mut bytes, pack.eye[1]);
    push_f32(&mut bytes, pack.eye[2]);
    push_f32(&mut bytes, pack.terrain_horizon_m);
    push_f32(&mut bytes, pack.fire.position[0]);
    push_f32(&mut bytes, pack.fire.position[1]);
    push_f32(&mut bytes, pack.fire.position[2]);
    push_f32(&mut bytes, pack.fire.strength);
    push_f32(&mut bytes, pack.fire.color[0]);
    push_f32(&mut bytes, pack.fire.color[1]);
    push_f32(&mut bytes, pack.fire.color[2]);
    push_f32(&mut bytes, pack.atmosphere_per_km);
    push_f32(&mut bytes, pack.floor_center[0]);
    push_f32(&mut bytes, pack.floor_center[1]);
    push_f32(&mut bytes, pack.floor_center[2]);
    push_f32(&mut bytes, pack.floor_half_x);
    push_f32(&mut bytes, pack.floor_half_z);
    push_f32(&mut bytes, pack.floor_color[0]);
    push_f32(&mut bytes, pack.floor_color[1]);
    push_f32(&mut bytes, pack.floor_color[2]);
    push_f32(&mut bytes, pack.view_right[0]);
    push_f32(&mut bytes, pack.view_right[1]);
    push_f32(&mut bytes, pack.view_right[2]);
    push_f32(&mut bytes, pack.view_tan);
    push_f32(&mut bytes, pack.view_up[0]);
    push_f32(&mut bytes, pack.view_up[1]);
    push_f32(&mut bytes, pack.view_up[2]);
    push_f32(&mut bytes, pack.view_parallel);
    push_f32(&mut bytes, pack.view_forward[0]);
    push_f32(&mut bytes, pack.view_forward[1]);
    push_f32(&mut bytes, pack.view_forward[2]);
    push_f32(&mut bytes, pack.view_aspect);
    for value in pack.ceiling {
        push_f32(&mut bytes, value);
    }
    for value in pack.sky {
        push_f32(&mut bytes, value);
    }
    push_f32(&mut bytes, pack.relative_z);
    for value in grid.occ.into_iter().chain(lamp_grid) {
        push_f32(&mut bytes, value);
    }
    for value in grid.dims {
        push_u32(&mut bytes, value);
    }
    let lamp_at = 0u32;
    let occ_at = lamp_at + lamps * 2;
    let spot_at = occ_at + occluders * 4;
    let grid_at = spot_at + u32::try_from(spots.len()).unwrap_or(0) * 2;
    for value in [lamp_at, occ_at, grid_at, grid.suns] {
        push_u32(&mut bytes, value);
    }
    for value in grid.at.into_iter().chain([pack.debug_view]) {
        push_u32(&mut bytes, value);
    }
    let scope = pack.scope_mask.map_or([0.; 8], crate::scope::ScopeMask::lighting_words);
    debug_assert_eq!(scope[7].to_bits(), 0, "scope word 7 is reserved for weather");
    for &value in &scope[..6] {
        push_f32(&mut bytes, value);
    }
    let night_offset = bytes.len();
    push_u32(&mut bytes, 0);
    let weather_offset = bytes.len();
    push_u32(&mut bytes, 0);
    for value in pack.monitor.unwrap_or_default().into_iter().flatten() {
        push_f32(&mut bytes, value);
    }
    // Negative coverage selects simulated cloud detail. The authored sheet
    // and the weather volume never use this uniform at the same time.
    for value in flow.map_or(pack.clouds, |[x, z, seconds]| [x, z, seconds, -1.]) {
        push_f32(&mut bytes, value);
    }
    for value in pack.beach.into_iter().flatten() {
        push_f32(&mut bytes, value);
    }
    debug_assert_eq!(bytes.len(), SCENE_TAIL);
    let mut next_spot = 0;
    for (i, lamp) in pack.lamps[..lamp_count].iter().enumerate() {
        push_f32(&mut bytes, lamp.pos[0]);
        push_f32(&mut bytes, lamp.pos[1]);
        push_f32(&mut bytes, lamp.pos[2]);
        // A negative tag points to the cone word after the occluders.
        let tag = if spots.get(next_spot).is_some_and(|(index, _)| *index == i) {
            let offset = spot_at + u32::try_from(next_spot).unwrap_or(0) * 2;
            next_spot += 1;
            -(offset as f32)
        } else {
            f32::from(lamp.directional)
        };
        push_f32(&mut bytes, tag);
        push_f32(&mut bytes, lamp.color[0]);
        push_f32(&mut bytes, lamp.color[1]);
        push_f32(&mut bytes, lamp.color[2]);
        push_f32(&mut bytes, if lamp.directional { 0.0 } else { lamp.range });
    }
    for occ in &pack.occs[..occ_count] {
        let (s, c) = occ.yaw.sin_cos();
        push_f32(&mut bytes, occ.center[0]);
        push_f32(&mut bytes, occ.center[1]);
        push_f32(&mut bytes, occ.center[2]);
        push_f32(&mut bytes, occ.shape);
        push_f32(&mut bytes, occ.half_x);
        push_f32(&mut bytes, occ.height);
        push_f32(&mut bytes, occ.half_z);
        push_f32(&mut bytes, occ.radius);
        push_f32(&mut bytes, occ.albedo[0]);
        push_f32(&mut bytes, occ.albedo[1]);
        push_f32(&mut bytes, occ.albedo[2]);
        push_f32(&mut bytes, occ.absorption);
        push_f32(&mut bytes, occ.reflectance);
        push_f32(&mut bytes, occ.color_mix);
        push_f32(&mut bytes, c);
        push_f32(&mut bytes, s);
    }
    for &(index, spot) in spots {
        for value in [spot.axis.x, spot.axis.y, spot.axis.z, spot.outer_cos] {
            push_f32(&mut bytes, value);
        }
        push_u32(&mut bytes, u32::try_from(index).unwrap_or(u32::MAX));
        push_u32(&mut bytes, u32::from(spot.soft_spill));
        push_u32(&mut bytes, beam_table);
        push_u32(&mut bytes, 0);
    }
    for word in grid.words.iter().chain(&beams) {
        push_u32(&mut bytes, *word);
    }
    while !bytes.len().is_multiple_of(16) {
        push_u32(&mut bytes, 0);
    }
    for light in pack.projectors.iter().flatten().take(projectors) {
        let p = light.origin;
        let d = light.direction.normalize();
        let [r, g, b] = light.color;
        for value in [
            p.x, p.y, p.z, light.range,
            d.x, d.y, d.z, light.radius,
            r, g, b, light.spread,
        ] {
            push_f32(&mut bytes, value);
        }
    }
    if let Some(sky) = pack.night_sky {
        let word = u32::try_from((bytes.len() - SCENE_TAIL) / 16).unwrap_or(0);
        bytes[night_offset..night_offset + 4].copy_from_slice(&word.to_ne_bytes());
        let m = sky.moon;
        for value in [m.x, m.y, m.z, sky.illuminated].into_iter().chain(sky.rotation) {
            push_f32(&mut bytes, value);
        }
    }
    if !weather.is_empty() {
        // Only the resident graphics scene can point at the sky, shelter and sun maps.
        // Offline draws and async copies keep these four words zero.
        bytes.extend_from_slice(tile);
        bytes.resize(bytes.len() + shadow_header, 0);
        let offset = u32::try_from((bytes.len() - SCENE_TAIL) / 16).unwrap_or(0);
        bytes[weather_offset..weather_offset + 4].copy_from_slice(&offset.to_ne_bytes());
        bytes.extend_from_slice(weather);
    }
    debug_assert!(
        bytes.len() <= SCENE_CAPACITY,
        "scene block is {} bytes",
        bytes.len()
    );
    bytes
}

/// Shared diffuse scale for the sky and water.
pub(crate) fn sky_scale(scene: &genos_scene::Scene) -> [f32; 3] {
    if scene.lighting.atmosphere_per_km > 0.0 && crate::gate::guard(crate::gate::SKY_SCATTERING) {
        if let Some(sun) = scene.lights().find(|l| genos_scene::is_sun(l)) {
            let height = -sun.direction.normalize().y;
            let scale = scene.night_sky.map_or(1., |sky| sky.ambient_scale(height));
            return scene.lighting.diffuse_sky_scale(height).map(|v| v * scale);
        }
    }
    scene.lighting.sky_ambient_scale()
}

pub(super) fn sky_of(scene: &genos_scene::Scene) -> [f32; 3] {
    let scale = sky_scale(scene);
    scene.sky.as_ref().map_or([0.0; 3], |sky| {
        [
            sky.color[0].max(0.0) * scale[0],
            sky.color[1].max(0.0) * scale[1],
            sky.color[2].max(0.0) * scale[2],
        ]
    })
}

/// The roof is a plane like the floor, so the light shaders test it directly and it
/// takes no occluder slot.
pub(super) fn ceiling_of(scene: &genos_scene::Scene) -> [f32; 4] {
    match &scene.ceiling {
        Some(ceiling) => [
            ceiling.height,
            ceiling.color[0],
            ceiling.color[1],
            ceiling.color[2],
        ],
        None => [0.0; 4],
    }
}

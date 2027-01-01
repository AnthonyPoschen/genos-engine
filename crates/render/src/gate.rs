//! Named production guards for lighting and render picture gates.
//!
//! A shipping build never enables the `knockout` feature, so [`guard`] is
//! always true. Tests that prove a gate grades the production behaviour run
//! with `--features knockout` and `GENOS_KNOCKOUT` set to the guard they are
//! removing. The gate must then go red.

pub const PARTICLE_BOUNCE: &str = "particle_bounce";
pub const PARTICLE_SORT: &str = "particle_sort";
pub const PARTICLE_TRANSPORT: &str = "particle_transport";

/// Allow the billowing density field in world-space emitters.
pub(crate) fn billows() -> bool {
    guard("billows")
}

/// Reset the temporal resolve when the atmospheric field changes.
pub const WEATHER_HISTORY: &str = "weather_history";

/// Keep transient meshes out of temporal colour history.
pub const TRANSIENT_HISTORY: &str = "transient_history";
pub const STREAKS: &str = "streaks";

/// Reproject native-resolution colour across frames.
pub const TEMPORAL_AA: &str = "temporal_aa";

/// Per-frame scene defocus before the interface pass.
pub const DEFOCUS: &str = "defocus";

pub const WEATHER_SURFACE: &str = "weather_surface";
pub const WEATHER_SHADOWS: &str = "weather_shadows";
pub const WEATHER_GRID: &str = "weather_grid";
pub const SKY_SCATTERING: &str = "sky_scattering";
pub const FOG_DEPTH: &str = "fog_depth";

/// The surface-cache value writes.
///
/// Stage F0 knocks this out so a presented-frame test can prove it reads the
/// picture. The passes still run: dropping the cache dispatches faults
/// lavapipe. The freeze bit stops the value write, so the probe mix stays.
/// There is no tile-fill pass yet.
pub const CACHE_FILL: &str = "cache_fill";

/// Include direct light from moving projectors.
pub const PROJECTORS: &str = "projectors";

/// Include direct lamp and sun light in the presented compose.
pub const DIRECT_IN_COMPOSE: &str = "direct_in_compose";

/// Include bounce (indirect) light in the presented compose.
pub const BOUNCE_IN_COMPOSE: &str = "bounce_in_compose";

/// A moving point lamp keeps a smooth wall.
///
/// Shipping pipelines specialize constant 0 to 4. Nonzero turns on the
/// importance cutoff (the value is not a lamp count) and constant 2 to 1
/// (a changed ball keeps history and reweights it). Constant 1 is the cache
/// slot count. Knocking this out sets 0 and 2 to 0: the pixel takes the
/// reservoir, and a changed ball drops that history. The presented wall grains.
pub const MOVING_LAMP_WALL: &str = "moving_lamp_wall";

/// A pixel shadow of a lamp or the sun aims at the disc.
///
/// Knocking this out aims that ray at the centre, so the presented penumbra
/// collapses to a hard edge.
pub const LAMP_DISC: &str = "lamp_disc";

/// The cone-traced cascades size their tables from the voxel layer's cap.
///
/// Knocking this out sizes them for a sixteenth of the screen's probes, so
/// cascade 0 runs past its cap, probes are dropped, and which ones depends on
/// the GPU's thread order: the presented frame no longer comes back bit for bit.
pub const CONE_TABLE_CAP: &str = "cone_table_cap";

/// The cone-traced cascades seat each probe on its field voxel's surface.
///
/// Knocking this out seats it on the mean of the pixels it stands for (the
/// stage-2 rule): the seat follows what the camera sees, and a turn moves it.
pub const CONE_FIELD_SEAT: &str = "cone_field_seat";

/// The cone-traced cascades write every point lamp into the lamp hash each frame.
///
/// Knocking this out writes the lamps once, when the field becomes resident,
/// and keeps that hash (the lamps baked into the field, as before): a lamp
/// that moves leaves its light where it was.
pub const CONE_LAMP_FOLLOW: &str = "cone_lamp_follow";

/// Trace direct light from the scene while the first cone field is unavailable.
pub const CONE_FIRST_FRAME: &str = "cone_first_frame";

/// Use the current lamp map immediately when a drag resumes after a pause.
pub const CONE_DRAG_SHADOW: &str = "cone_drag_shadow";

/// Apply rigid moving occluders at the receiver on the current frame.
pub const CONE_MOVING_OCCLUDERS: &str = "cone_moving_occluders";

/// Check visibility to the probes used for voxel lighting, merging and pixel gathering.
pub const CONE_FACE_SIGHT: &str = "cone_face_sight";

/// Check the complete segment from each cone to its coarse samples.
pub const CONE_WALL_VISIBILITY: &str = "cone_wall_visibility";

/// Keep a wall probe backed by its face and reject obstructed lamp bounce.
pub const CONE_CORNER_BOUNCE: &str = "cone_corner_bounce";

/// Reject glancing lamp samples when a solid covers the whole lamp.
pub const CONE_GRAZING_LAMP: &str = "cone_grazing_lamp";

/// Filter the distance field along short rays to prevent stripes and jagged edges.
pub const CONE_CONTACT_SHADOW: &str = "cone_contact_shadow";

/// Preserve floor contacts and intersections of analytic shadows.
pub const CONE_LAMP_OUTLINE: &str = "cone_lamp_outline";

/// Evaluate both edges of a box shadow at a corner.
pub const CONE_LAMP_CORNER: &str = "cone_lamp_corner";

/// Extend a lamp shadow edge without extending the far surface behind it.
pub const CONE_LAMP_EDGE: &str = "cone_lamp_edge";

/// Let world probes use finer lamp map tiles already traced for the screen.
pub const CONE_WORLD_LAMP_DETAIL: &str = "cone_world_lamp_detail";

/// Keep the lamp from casting a shadow across a continuous fold.
pub const CONE_FOLD_SHADOW: &str = "cone_fold_shadow";

/// Fade indirect light as faces leave the world layer.
pub const CONE_WORLD_FADE: &str = "cone_world_fade";

/// The cone-traced cascades give a metal its specular light: the sun's and
/// the lamps' highlights and the specular cone (`cone_cascades.specular`).
///
/// Knocking this out draws a metal with its diffuse albedo alone, base
/// colour times (1 - metallic), as before: a full metal is black.
pub const CONE_SPECULAR: &str = "cone_specular";

/// The cone-traced cascades keep clip-volume swaps and bounce updates steady
/// while walking: eye-centred clip-level fades, per-LOD march floors, and
/// view-independent world-layer bounce updates.
///
/// Knocking this out reverts to clip-box-edge LOD snaps, finest-level marches
/// across clip edges, and screen-probe bounce mixing: walking past a clip
/// volume boundary pops the presented frame.
pub const CONE_CLIP_STABLE: &str = "cone_clip_stable";

/// Run the independent field update beside geometry. Knockout keeps both on graphics.
pub const CONE_ASYNC: &str = "cone_async";

/// Rasterize the magnified field inside the moving optic.
pub const NATIVE_SCOPE: &str = "native_scope";

/// Reconstruct lit surfaces through the magnified projection.
pub const SCOPE_LIGHTING: &str = "scope_lighting";

/// Draw the selected branch range for each placement.
pub const PLANT_FORKS: &str = "plant_forks";

/// Project atlas panels with the same camera matrix as the surrounding mesh.
pub const ATLAS_PANEL_VIEW: &str = "atlas_panel_view";

/// A magnified optic is a screen-space lens: the frame is rendered once at
/// 1x and the lens magnifies it (`scope::ScopeView::render_tan`, ADR 0052).
///
/// Knocking this out brings back the zoom of the whole camera (ADR 0051): the
/// chart in the lens is still 4x, but the chart outside the lens is 4x too.
pub const SCOPE_SCREEN_LENS: &str = "scope_screen_lens";

/// The exit pupil of a magnified optic vignettes the image (the scope shadow).
///
/// Knocking this out passes all light for any eye place: an off-axis eye
/// sees no crescent.
pub const SCOPE_EXIT_PUPIL: &str = "scope_exit_pupil";

/// A magnified lens accumulates jittered frames while the view is steady.
///
/// Knocking this out shows one reconstructed frame (bicubic only): the
/// magnified edge stays four pixels wide.
pub const SCOPE_LENS_ACCUMULATES: &str = "scope_lens_accumulates";

/// The lens uses no render image: its history is a storage buffer.
///
/// Knocking this out creates a lens image, as a picture-in-picture target
/// would.
pub const SCOPE_ONE_VIEW: &str = "scope_one_view";

/// A reflex sight's dot is drawn in the direction of its parallax-free point.
///
/// Knocking this out draws the dot where it is on the glass: it moves on the
/// target when the eye moves in the window.
pub const RETICLE_AT_INFINITY: &str = "reticle_at_infinity";

/// A shared material atlas streams the mip its finest visible draw needs.
///
/// Knocking this out lets the nearest visible draw set the demand, as before:
/// a near draw with large texels holds the atlas at a coarse mip, and a
/// farther draw with fine texels on the same atlas draws as square blocks.
pub const ATLAS_FINEST_DRAW: &str = "atlas_finest_draw";

/// The stretch of a resident atlas mip into the sampled image filters linearly.
///
/// Knocking this out stretches it with nearest filtering, as before: a coarse
/// resident mip draws as square blocks.
pub const ATLAS_LINEAR_STRETCH: &str = "atlas_linear_stretch";
/// Filter small opaque details from a pyramid of the published colour atlas.
pub const ATLAS_MINIFY: &str = "atlas_minify";

/// Write Nanite visibility-buffer shading directly into the live Lighting v3 G-buffer.
pub const NANITE_VIS_GBUFFER: &str = "nanite_vis_gbuffer";

/// Remap texture coordinates into the strips of an oversized atlas.
pub const ATLAS_STRIPS: &str = "atlas_strips";

/// Shift opaque texture coordinates according to the mapped surface height.
pub const DETAIL_HEIGHT: &str = "detail_height";

/// Preserve small but valid tangent axes as the eye approaches a mesh.
pub const NORMAL_DISTANCE: &str = "normal_distance";

/// Preserve the direction of the normal map across mirrored UVs.
pub const NORMAL_ORIENTATION: &str = "normal_orientation";

/// Apply wear and dirt to a surface at draw time. Knocking this out leaves
/// the baked appearance in place for every setting.
pub const RUNTIME_FINISH: &str = "runtime_finish";

/// Preserve resident vertices when the device buffer grows.
pub const SHAPE_GROWTH: &str = "shape_growth";

/// Project close terrain surfaces relative to the eye.
pub const TERRAIN_DEPTH: &str = "terrain_depth";

/// Draw a planar mirror using the current rigid mesh pose.
pub const MESH_MIRROR: &str = "mesh_mirror";

/// Blend thin panes over the lit scene.
pub const THIN_GLASS: &str = "thin_glass";
/// Blend terrain height, normal and albedo toward the next level.
pub const TERRAIN_MORPH: &str = "terrain_morph";
/// Replace below-horizon sky with terrain reflection for escaping cones.
pub const TERRAIN_SKY: &str = "terrain_sky";
/// Include nearby ground reflectance in the cone field.
pub const TERRAIN_BOUNCE: &str = "terrain_bounce";
/// Keep distinct ground surfaces beneath overhangs in the cone field.
pub const TERRAIN_OVERHANG: &str = "terrain_overhang";
/// Include the sides and undersides of opaque landscape models in the cone field.
pub const LANDSCAPE_FACES: &str = "landscape_faces";
/// Resolve nearby diffuse visibility on the actual landscape triangles.
pub const LANDSCAPE_VISIBILITY: &str = "landscape_visibility";
/// Finish the replacement field before showing its indirect light.
pub const LANDSCAPE_READY: &str = "landscape_ready";
/// Keep light from the bottom of a narrow joint off the adjacent panels.
pub const LANDSCAPE_PLANE: &str = "landscape_plane";
pub const LANDSCAPE_DISTANT: &str = "landscape_distant";
/// Let resident landscape meshes block direct sunlight.
pub const LANDSCAPE_SUN: &str = "landscape_sun";

/// Sample and draw moving water at the simulation time.
pub const WATER_CLOCK: &str = "water_clock";
/// Send the wave train to the procedural ocean draw.
pub const OCEAN_WAVES: &str = "ocean_waves";
/// Whiten compressed wave crests when the reflection setting is on.
pub const CREST_FOAM: &str = "crest_foam";
/// Illuminate water from the scene sun above the horizon.
pub const WATER_LIGHT: &str = "water_light";
/// Shade each water region with its own scattering color and clarity.
pub const WATER_APPEARANCE: &str = "water_appearance";
/// Trace visible opaque geometry in the water reflection.
pub const WATER_REFLECTIONS: &str = "water_reflections";
/// Focus sunlight on submerged receivers.
pub const WATER_CAUSTICS: &str = "water_caustics";
/// Resolve the waterline on the near plane when the eye crosses the surface.
pub const WATERLINE: &str = "waterline";
/// Attach the water geometry prepared by the simulation thread.
pub const PREPARED_WATER: &str = "prepared_water";
/// Upload the automatic worker's vertices in an ordinary draw.
pub const WATER_WORKER: &str = "water_worker";
/// Add wakes when a moving body cuts across the surface.
pub const WATER_WAKE: &str = "water_wake";
pub const STRAND_BEND: &str = "strand_bend";
pub const LEAF_DETAIL: &str = "leaf_detail";
pub const LEAF_LIGHT: &str = "leaf_light";
pub const GRASS_COVER: &str = "grass_cover";
pub const GRASS_CANOPY: &str = "grass_canopy";
pub const GRASS_CLUMPS: &str = "grass_clumps";
pub const GRASS_LOD: &str = "grass_lod";

/// Apply source glTF occlusion to indirect light.
pub const GLTF_OCCLUSION: &str = "gltf_occlusion";

/// True when the named production guard is in force.
#[must_use]
#[inline]
pub fn guard(name: &str) -> bool {
    #[cfg(not(feature = "knockout"))]
    {
        let _ = name;
        true
    }
    #[cfg(feature = "knockout")]
    {
        !knocked_out(name)
    }
}

#[cfg(feature = "knockout")]
fn knocked_out(name: &str) -> bool {
    knockout_list().iter().any(|item| item == name)
}

/// Comma-separated guard names listed in `GENOS_KNOCKOUT`.
#[cfg(feature = "knockout")]
#[allow(
    clippy::disallowed_methods,
    reason = "test-only feature: CI sets GENOS_KNOCKOUT for one cargo test process"
)]
fn knockout_list() -> Vec<String> {
    match std::env::var("GENOS_KNOCKOUT") {
        Ok(value) => value
            .split(',')
            .map(str::trim)
            .filter(|item| !item.is_empty())
            .map(str::to_string)
            .collect(),
        Err(_) => Vec::new(),
    }
}

#[cfg(all(test, not(feature = "knockout")))]
mod tests {
    #[test]
    fn a_named_guard_stays_on_in_the_shipping_build() {
        assert!(super::guard(super::CACHE_FILL));
        assert!(super::guard(super::WEATHER_SURFACE));
        assert!(super::guard(super::WEATHER_GRID));
        assert!(super::guard(super::SKY_SCATTERING));
        assert!(super::guard(super::WEATHER_SHADOWS));
        assert!(super::guard(super::FOG_DEPTH));
        assert!(super::guard(super::TEMPORAL_AA));
        assert!(super::guard(super::TRANSIENT_HISTORY));
        assert!(super::guard(super::STREAKS));
        assert!(super::billows());
        assert!(super::guard(super::WEATHER_HISTORY));
        assert!(super::guard(super::DEFOCUS));
        assert!(super::guard(super::DIRECT_IN_COMPOSE));
        assert!(super::guard(super::BOUNCE_IN_COMPOSE));
        assert!(super::guard(super::MOVING_LAMP_WALL));
        assert!(super::guard(super::LAMP_DISC));
        assert!(super::guard(super::CONE_TABLE_CAP));
        assert!(super::guard(super::CONE_FIELD_SEAT));
        assert!(super::guard(super::CONE_LAMP_FOLLOW));
        assert!(super::guard(super::CONE_DRAG_SHADOW));
        assert!(super::guard(super::CONE_MOVING_OCCLUDERS));
        assert!(super::guard(super::CONE_FACE_SIGHT));
        assert!(super::guard(super::CONE_WALL_VISIBILITY));
        assert!(super::guard(super::CONE_CORNER_BOUNCE));
        assert!(super::guard(super::CONE_GRAZING_LAMP));
        assert!(super::guard(super::CONE_FOLD_SHADOW));
        assert!(super::guard(super::CONE_CONTACT_SHADOW));
        assert!(super::guard(super::CONE_LAMP_CORNER));
        assert!(super::guard(super::CONE_LAMP_OUTLINE));
        assert!(super::guard(super::CONE_LAMP_EDGE));
        assert!(super::guard(super::CONE_WORLD_LAMP_DETAIL));
        assert!(super::guard(super::CONE_WORLD_FADE));
        assert!(super::guard(super::CONE_SPECULAR));
        assert!(super::guard(super::CONE_CLIP_STABLE));
        assert!(super::guard(super::ATLAS_PANEL_VIEW));
        assert!(super::guard(super::SCOPE_SCREEN_LENS));
        assert!(super::guard(super::SCOPE_EXIT_PUPIL));
        assert!(super::guard(super::SCOPE_LENS_ACCUMULATES));
        assert!(super::guard(super::SCOPE_ONE_VIEW));
        assert!(super::guard(super::RETICLE_AT_INFINITY));
        assert!(super::guard(super::DETAIL_HEIGHT));
        assert!(super::guard(super::NORMAL_DISTANCE));
        assert!(super::guard(super::NORMAL_ORIENTATION));
        assert!(super::guard(super::RUNTIME_FINISH));
        assert!(super::guard(super::TERRAIN_DEPTH));
        assert!(super::guard(super::TERRAIN_MORPH));
        assert!(super::guard(super::GLTF_OCCLUSION));
        assert!(super::guard(super::TERRAIN_SKY));
        assert!(super::guard(super::TERRAIN_BOUNCE));
        assert!(super::guard(super::TERRAIN_OVERHANG));
        assert!(super::guard(super::LANDSCAPE_FACES));
        assert!(super::guard(super::LANDSCAPE_VISIBILITY));
        assert!(super::guard(super::LANDSCAPE_SUN));
        assert!(super::guard(super::WATER_CLOCK));
        assert!(super::guard(super::OCEAN_WAVES));
        assert!(super::guard(super::CREST_FOAM));
        assert!(super::guard(super::WATER_LIGHT));
        assert!(super::guard(super::WATER_CAUSTICS));
        assert!(super::guard(super::WATERLINE));
        assert!(super::guard(super::PREPARED_WATER));
        assert!(super::guard(super::WATER_WORKER));
        assert!(super::guard(super::WATER_REFLECTIONS));
        assert!(super::guard(super::WATER_APPEARANCE));
        assert!(super::guard(super::WATER_WAKE));
        assert!(super::guard(super::STRAND_BEND));
        assert!(super::guard(super::GRASS_COVER));
        assert!(super::guard(super::GRASS_CANOPY));
        assert!(super::guard(super::GRASS_CLUMPS));
        assert!(super::guard(super::GRASS_LOD));
        assert!(super::guard(super::SHAPE_GROWTH));
        assert!(super::guard(super::ATLAS_MINIFY));
        assert!(super::guard(super::NANITE_VIS_GBUFFER));
        assert!(super::guard("unknown_guard"));
    }
}

#!/usr/bin/env bash
# Run the presented-frame gates normally (they must pass), then again with
# each production guard knocked out (that gate must fail).
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"

# Resource samples go to the runner PVC. A missing PVC, or any logging
# error, leaves the gate result unchanged.
diag="$root/scripts/ci-gate-knockout-diag.sh"
bash "$diag" start || true
trap 'bash "$diag" stop || true' EXIT
gate_sample() {
  bash "$diag" sample "$1" "$2" || true
}

# House /runner-work is 80Gi and the pod memory cap is 16Gi. Print both at
# the phase boundaries so a runner that disappears mid-job leaves the last
# disk and peak-memory numbers in the log.
report_resources() {
  echo "ci-gate-knockout: $1"
  du -sh /runner-work || true
  cat /sys/fs/cgroup/memory.peak || true
}

# A leftover target/ from an earlier job, plus the guards-on build and the
# knockout rebuild, can fill the 80Gi volume. Drop it before each phase.
rm -rf target
report_resources "start"

# binary:test:guard
tests=(
  "froxel_gpu:daylight::clear_sky_matches_integrated_air_columns:sky_scattering"
  "froxel_gpu:daylight::still_water_mirrors_the_solar_disk:water_light"
  "froxel_gpu:daylight::moving_bank_shades_the_reflected_disk_under_a_clear_sun:weather_grid"
  "froxel_gpu:daylight::coastal_descent_tracks_one_cloud_on_glass_water_and_land:weather_grid"
  "froxel_gpu:temporal_history_follows_a_sudden_weather_change:weather_history"
  "froxel_gpu:cloud_shadow_tracks_receiver_height_and_matches_the_air_column:weather_shadows"
  "froxel_gpu:projected_cloud_centroid_stays_fixed_when_the_camera_moves:weather_shadows"
  "froxel_gpu:projected_sunlight_reuses_only_matching_world_rays:weather_shadows"
  "froxel_gpu:cloud_motion::projected_sunlight_keeps_the_coastal_shadow_during_a_climb:weather_shadows"
  "froxel_gpu:cloud_motion::sky_and_projected_sunlight_follow_cloud_phase:weather_grid"
  "froxel_gpu:cloud_motion::high_cloud_detail_advects_continuously_over_a_fixed_observer:weather_grid"
  "froxel_gpu:weather_surface_distinguishes_water_snow_and_shelter:weather_surface"
  "froxel_gpu:weather_surface_uses_local_water_only_at_its_support:weather_surface"
  "froxel_gpu:weather_surface_sheds_pools_before_losing_snow_on_steep_ground:weather_surface"
  "froxel_gpu:opaque_cloud_hides_the_far_bank_as_well_as_the_wall:weather_grid"
  "froxel_gpu:visible_weather_matches_the_cpu_through_a_distant_bank:weather_grid"
  "froxel_gpu:storm_fringe_matches_aircraft_visibility:weather_grid"
  "froxel_gpu:fog_transmission_stops_at_the_visible_wall:fog_depth"
  "gate_presented:small_leaves_have_surface_detail:leaf_detail"
  "gate_presented:leaves_transmit_backlight:leaf_light"
  "particles_light:a_dense_cloud_receives_indirect_light_from_the_cone_field:particle_bounce"
  "particles_light:overlapping_clouds_composite_in_depth_order_from_either_side:particle_sort"
  "particles_light:sunlight_scattered_inside_a_cloud_reaches_its_shaded_side:particle_transport"
  "particles_light:an_offscreen_cloud_shades_and_lights_the_floor_until_cleared:particle_transport"
  "material_stream:a_material_beyond_the_device_limit_keeps_its_colour:atlas_strips"
  "gate_presented:projectors_follow_the_light_and_clear_when_removed:projectors"
  "gate_presented:a_mesh_mirror_follows_its_pose_and_respects_depth:mesh_mirror"
  "gate_presented:monitor_keeps_the_sensor_horizon_in_fog:weather_grid"
  "gate_presented:a_fog_bank_in_front_of_glass_hides_the_pane_but_a_bank_behind_does_not:weather_grid"
  "gate_presented:passing_cloud_dims_the_sun_reflected_by_glass:weather_grid"
  "gate_presented:terrain_visibility::cloud_shadow_follows_a_slope:weather_shadows"
  "gate_presented:thin_glass_transmits_the_scene_and_stays_behind_opaque_objects:thin_glass"
  "gate_presented:transient_defocus_softens_the_presented_world_and_releases_it:defocus"
  "gate_presented:water_flows_below_a_dry_deck:water_clock"
  "gate_presented:river_motion_reaches_the_far_bank:water_clock"
  "gate_presented:the_gpu_ocean_matches_the_sampled_waterline:ocean_waves"
  "gate_presented:crest_foam_tracks_compressed_waves:crest_foam"
  "gate_presented:water_colour_follows_daylight_and_submerged_depth:water_light"
  "gate_presented:water_appearance_follows_the_region_and_the_eye:water_appearance"
  "gate_presented:a_visible_object_colours_its_water_reflection:water_reflections"
  "gate_presented:caustics_light_submerged_surfaces_only_in_sunlight:water_caustics"
  "gate_presented:surfacing_splits_the_view_at_the_waterline:waterline"
  "gate_presented:ordinary_draws_start_water_only_for_wet_worlds:water_worker"
  "gate_presented:prepared_water_matches_a_serial_draw_with_a_changing_overlay:prepared_water"
  "gate_presented:a_wake_requires_motion_through_water:water_wake"
  "gate_presented:anisotropic_normals_preserve_crosswise_detail_under_minification:atlas_minify"
  "gate_presented:minified_stripes_stay_stable_with_a_sharp_atlas_neighbour:atlas_minify"
  "gate_presented:shape_growth_preserves_the_previous_draw:shape_growth"
  "gate_presented:native_glass_resolves_the_chart_and_preserves_the_periphery:native_scope"
  "gate_presented:native_glass_resolves_the_chart_and_preserves_the_periphery:scope_lighting"
  "gate_presented:strand_guides_move_the_tips_but_leave_roots_planted:strand_bend"
  "gate_presented:grass_cover_survives_above_the_last_blades_and_respects_erasure:grass_cover"
  "gate_presented:grass_clumps_cover_a_distant_hill_and_settle_towards_the_ridge:grass_clumps"
  "gate_presented:grass_clumps_thin_across_the_valley_from_35_m:grass_clumps"
  "gate_presented:waist_high_grass_keeps_texture_without_a_horizontal_seam:grass_canopy"
  "gate_presented:grass_lod_fades_a_tuft_before_evicting_its_patch:grass_lod"
  "gate_presented:terrain_morph_moves_the_surface_and_blends_its_material:terrain_morph"
  "gate_presented:terrain_depth_separates_nearby_surfaces_far_from_the_origin:terrain_depth"
  "gate_presented:a_landscape_occlusion_map_only_attenuates_bounce:gltf_occlusion"
  "gate_presented:terrain_sky_lights_a_lid_more_than_its_shaded_side:terrain_sky"
  "gate_presented:cloud_shadows_only_the_lunar_part_of_sky_light:weather_shadows"
  "gate_presented:cloud_over_the_floor_dims_reflected_sun_and_releases_it:weather_shadows"
  "gate_presented:landscape_cloud_changes_during_initial_visibility_tracing:weather_shadows"
  "gate_presented:terrain_bounces_sunlight_in_the_colour_of_the_sampled_texels:terrain_bounce"
  "gate_presented:terrain_under_a_roof_reflects_its_colour_in_shade:terrain_overhang"
  "gate_presented:landscape_side_reflects_its_texture_onto_the_wall:landscape_faces"
  "gate_presented:landscape_floor_joint_keeps_the_panel_tops_bright:landscape_plane"
  "gate_presented:landscape_hangar_keeps_its_shade_from_first_approach_to_exit:landscape_distant"
  "gate_presented:landscape_hangars_relight_on_return:landscape_distant"
  "gate_presented:landscape_bounce_stays_steady_when_the_field_moves:landscape_ready"
  "gate_presented:landscape_walls_stop_sun_and_sky_bounce_when_closed:landscape_visibility"
  "gate_presented:hangar::dense_landscape_keeps_the_near_walls_closed:landscape_visibility"
  "gate_presented:a_near_lamp_survives_a_crowded_landscape_and_still_casts_shadows:landscape_sun"
  "gate_presented:billows::billows_resolve_finer_edges_than_smooth_clouds:billows"
  "gate_presented:translucent_streaks_obey_depth_and_share_the_particle_pass:streaks"
  "gate_presented:transient_snow_releases_the_background_in_one_frame:transient_history"
  "gate_presented:temporal_aa_stabilises_a_pan_across_thin_ribs:temporal_aa"
  "gate_presented:landscape_props_block_the_sun_until_hidden:landscape_sun"
  "gate_presented:curved_runway_keeps_sunlight_and_real_shadows:landscape_sun"
  "gate_presented:approaching_a_surface_keeps_its_normal_map:normal_distance"
  "gate_presented:mirroring_u_preserves_the_normal_along_v:normal_orientation"
  "gate_presented:the_direct_light_is_in_the_presented_frame:${DIRECT_GUARD:-direct_in_compose}"
  "gate_presented:the_bounce_adds_light_to_the_presented_frame:${BOUNCE_GUARD:-bounce_in_compose}"
  "gate_presented:the_runtime_finish_changes_the_presented_surface:${FINISH_GUARD:-runtime_finish}"
  "gate_presented:height_changes_the_silhouette_of_a_uniform_card:detail_height"
  "gate_presented:detail_height_shifts_raised_and_recessed_edges:detail_height"
  "gate_presented:terrain_height_survives_the_change_to_coarser_grain:detail_height"
  "restir_moving_grain:a_moving_point_lamp_does_not_grain_a_flat_wall:${WALL_GUARD:-moving_lamp_wall}"
  "penumbra:the_penumbra_is_in_the_presented_frame:${DISC_GUARD:-lamp_disc}"
  "cone_stability:the_cone_cascades_drop_nothing_and_turn_back_to_the_same_frame:${CONE_CAP_GUARD:-cone_table_cap}"
  "cone_stability:the_lamp_lights_the_wall_on_the_first_presented_frame:cone_first_frame"
  "cone_stability:a_turn_of_the_head_does_not_move_a_cone_probe:${CONE_SEAT_GUARD:-cone_field_seat}"
  "cone_stability:a_moved_lamp_lights_from_its_new_place_in_the_next_frame:${CONE_LAMP_GUARD:-cone_lamp_follow}"
  "cone_moving_shadow:a_lamp_drag_after_a_pause_uses_the_current_shadow:${CONE_DRAG_GUARD:-cone_drag_shadow}"
  "cone_moving_shadow:a_rolling_wheel_keeps_its_shadow_and_leaves_no_trail:cone_moving_occluders"
  "cone_stability:a_wall_blocks_lamp_and_bounce_at_eight_kilometres:${CONE_FACE_SIGHT_GUARD:-cone_face_sight}"
  "cone_stability:the_room_corner_blocks_bounce_after_a_resize:cone_wall_visibility"
  "cone_stability:raising_a_lamp_past_the_wall_does_not_flash_the_inner_bay:cone_corner_bounce"
  "cone_stability:a_grazing_lamp_does_not_flash_below_the_wall_top:cone_grazing_lamp"
  "cone_stability:a_moving_lamp_does_not_flash_in_curtain_folds:cone_fold_shadow"
  "cone_stability:a_grazing_lamp_does_not_stripe_flat_stone:cone_contact_shadow"
  "cone_stability:a_straight_lip_casts_a_smooth_shadow:cone_contact_shadow"
  "cone_stability:the_red_box_casts_no_detached_shadow_lines:cone_lamp_edge"
  "cone_stability:the_red_box_shadow_has_no_steps_or_spikes_at_its_corners:cone_lamp_corner"
  "cone_stability:the_room_shadows_keep_their_outlines_as_the_lamp_moves:cone_lamp_outline"
  "cone_stability:a_moving_lamp_does_not_flash_bounce_on_the_pillar_base:cone_world_lamp_detail"
  "cone_stability:leaving_the_world_layer_does_not_switch_off_a_wall_at_once:${CONE_WORLD_FADE_GUARD:-cone_world_fade}"
  "cone_stability:a_clip_volume_swap_keeps_the_presented_frame_steady:${CONE_CLIP_STABLE_GUARD:-cone_clip_stable}"
  "cone_specular:a_metal_shows_what_it_reflects:${CONE_SPECULAR_GUARD:-cone_specular}"
  "cone_specular:only_wet_ground_reflects_the_sky_on_a_nonmetal:${CONE_SPECULAR_GUARD:-cone_specular}"
  "scope_picture:atlas_stays_on_the_display_when_the_eye_turns:atlas_panel_view"
  "scope_picture:the_acog_magnifies_four_times_and_the_rest_stays_at_1x:${SCOPE_LENS_GUARD:-scope_screen_lens}"
  "scope_picture:an_off_axis_eye_sees_the_crescent_where_the_optics_put_it:${SCOPE_PUPIL_GUARD:-scope_exit_pupil}"
  "scope_picture:the_reflex_dot_stays_on_the_target_when_the_eye_moves:${RETICLE_GUARD:-reticle_at_infinity}"
  "scope_picture:a_steady_view_through_the_lens_is_sharp_after_accumulation:${SCOPE_HISTORY_GUARD:-scope_lens_accumulates}"
  "scope_picture:the_lens_makes_no_render_image:${SCOPE_ONE_VIEW_GUARD:-scope_one_view}"
  "atlas_stream:a_far_fine_draw_is_sharp_beside_a_near_coarse_one:${ATLAS_FINEST_GUARD:-atlas_finest_draw}"
  "atlas_stream:a_coarse_resident_mip_draws_a_ramp_not_a_step:${ATLAS_STRETCH_GUARD:-atlas_linear_stretch}"
  "nanite_presented:nanite_meshes_render_through_live_lighting_v3_and_present:nanite_vis_gbuffer"
)

# The knockout feature must stay test-only, and it is never a default.
# genos-render owns it. genos-stress forwards it so the fill gate
# (examples/stress/tests/fill_knockout.rs) can compile the guard out.
# That forward is not a default. No other manifest may name it.
if git grep -n knockout -- '*.toml' \
  ':!crates/render/Cargo.toml' \
  ':!examples/stress/Cargo.toml' | grep .; then
  echo "FAIL: a manifest other than genos-render or the stress fill forward names knockout" >&2
  exit 1
fi
if grep -nE '^default *=.*knockout' crates/render/Cargo.toml examples/stress/Cargo.toml; then
  echo "FAIL: knockout is a default feature" >&2
  exit 1
fi
if ! grep -q '^knockout = \["genos-render/knockout"\]$' examples/stress/Cargo.toml; then
  echo "FAIL: genos-stress knockout forward is not genos-render/knockout" >&2
  exit 1
fi

echo "==> presented-frame gates, guards on"
gate_sample baseline froxel_gpu
cargo test -p genos-render --test froxel_gpu -- --test-threads=1 --nocapture
gate_sample baseline particles_light
cargo test -p genos-render --test particles_light -- --test-threads=1 --nocapture
gate_sample baseline gate_presented
cargo test -p genos-render --test gate_presented -- --test-threads=1 --nocapture
gate_sample baseline restir_moving_grain
cargo test -p genos-render --test restir_moving_grain -- --test-threads=1 --nocapture
gate_sample baseline penumbra
cargo test -p genos-render --test penumbra the_penumbra_is_in_the_presented_frame -- --test-threads=1 --exact --nocapture
gate_sample baseline cone_stability
cargo test -p genos-render --test cone_stability -- --test-threads=1 --nocapture
gate_sample baseline cone_moving_shadow_drag
cargo test -p genos-render --test cone_moving_shadow a_lamp_drag_after_a_pause_uses_the_current_shadow -- --exact --nocapture
gate_sample baseline cone_moving_shadow_wheel
cargo test -p genos-render --test cone_moving_shadow a_rolling_wheel_keeps_its_shadow_and_leaves_no_trail -- --exact --nocapture
gate_sample baseline cone_specular
cargo test -p genos-render --test cone_specular -- --test-threads=1 --nocapture
gate_sample baseline scope_picture
cargo test -p genos-render --test scope_picture -- --test-threads=1 --nocapture
gate_sample baseline material_stream
cargo test -p genos-render --test material_stream a_material_beyond_the_device_limit_keeps_its_colour -- --exact
gate_sample baseline atlas_stream
cargo test -p genos-render --test atlas_stream -- --test-threads=1 --nocapture
gate_sample baseline nanite_presented
cargo test -p genos-render --test nanite_presented -- --test-threads=1 --nocapture

report_resources "baseline done"
rm -rf target
report_resources "knockout start"

for entry in "${tests[@]}"; do
  binary=${entry%%:*}
  rest=${entry#*:}
  name=${rest%:*}
  guard=${rest##*:}
  echo "==> knockout ${guard} on ${name} (must go red)"
  log=$(mktemp)
  set +e
  gate_sample knockout "$name"
  GENOS_KNOCKOUT="$guard" cargo test -p genos-render --features knockout --test "$binary" \
    "$name" -- --test-threads=1 --exact 2>&1 | tee "$log"
  status=${PIPESTATUS[0]}
  set -e
  if [[ "$status" -eq 0 ]]; then
    # A passing test hides its output. Run it once more for the numbers it grades.
    gate_sample knockout "$name"
    GENOS_KNOCKOUT="$guard" cargo test -p genos-render --features knockout --test "$binary" \
      "$name" -- --test-threads=1 --exact --nocapture 2>&1 | grep -E "gate|presented|^test " || true
    echo "FAIL: ${name} still passed with GENOS_KNOCKOUT=${guard}" >&2
    exit 1
  fi
  # A build error or a missing test also exits non-zero; only the gate's own
  # assertion failing counts as red.
  if ! grep -qE "^test ${name} \.\.\. FAILED" "$log" || ! grep -q "(guard ${guard})" "$log"; then
    echo "FAIL: ${name} exited ${status} under knockout ${guard}, but not from its own assertion" >&2
    exit 1
  fi
  rm -f "$log"
  echo "PASS: ${name} went red under knockout ${guard} (cargo status ${status})"
done

echo "gate-knockout: all listed gates pass with guards on and fail under knockout"

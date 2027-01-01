# CPU weather

Use `genos_scene::weather::WeatherGrid` from the simulation tick. A column holds five layers up to 3,000 m above its ground height.
Grid coordinates use the minimum XZ corner in map meters. Rows advance along positive Z.
Sample absolute altitude with `weather_at`. At a graded site pass the absolute point and detailed
surface height to `air_over_terrain`. Use `air_above_ground` for a station
relative to the simulated column. Use `visible_extinction_at` for sight
above the local ceiling where a higher neighbour can still contribute.
With local sites, pass their iterator to `visible_extinction_with_sites`
on the regional grid. This selects the local field at the sample and
excludes covered regional neighbours just outside its edge, matching
`optics_with_sites`. The grids must agree on elapsed time even when the
local grid advances ten times as often.
The grid rejects queries outside its bounds or at a different tick. Keep snapshots for earlier ticks.

For a transient editor preview, clone the grid and call `replace_columns`
on the copy. The edit preserves the simulation tick and climate normals.
Invalid columns or a count mismatch leave the copy unchanged. Apply the
same preview to overlapping local grids before uploading the nested field.

For aircraft use `airflow_at([x, altitude, z], tick)`. It interpolates
wind and density between layer centres at the same altitude above sea
level in each neighbouring column. At a cutting it holds the nearest
surface value. Above the highest centre it holds wind, temperature and
humidity fixed and continues the 8,400 m pressure scale height. This
extrapolation keeps lift continuous across the 3 km solver boundary. It
does not predict upper-level weather. Solver stores and optical queries
still use the finite columns. The caller provides a valid position and
selects the active grid. Separate site boundaries can still differ.

After saving the bank fixture below, run
`cargo run -p genos-weather -- airflow genos-debug/weather/bank 20 3000.01 5`.
The bank has density 0.878505 kg/m³ there and 0.878507 at 2999.99 m.
Use `cargo test -p genos-scene airflow` for crossings on sloping ground.
A direct layer lookup in a coastal climb previously changed density
from 1.118 to 0.976 kg/m³ at the 800 m boundary.

`step_local` takes a forcing for each column. It transports air across shared faces before each vertical exchange.
The grid uses 1 s steps at spacing up to 256 m and 10 s otherwise. A caller can supply a boundary column.
Monitor external precipitation, transport fluxes, runoff and total water in mm. Separate grids do not exchange fluxes automatically.

A nonzero `Forcing::cloud.turnover_per_h` exchanges heat and moisture in the 800–3,000 m
layer with an unresolved cloud above it. The replaced fraction is
`1 − exp(−turnover_per_h × hours)`. The incoming air carries its own temperature,
a specified fraction of saturation and a condensate depth in mm. Its water
passes through phase changes and fallout before reaching the surface. Include
`cloud_in_mm − cloud_out_mm` in the water budget. The default exchange is zero.
The caller supplies the same forcing on replicas and during replay. No
additional state is stored in snapshots.

The bulk rain model leaves up to 0.06 g/kg of suspended liquid in each
layer. This tuning value allows a dilute cloud to dim the sky without
producing rain. Use `Air::rain_water_g_kg` for the excess subject to
fallout. All suspended water still contributes to extinction, phase
changes and the water budget. Ice uses the original snowfall rate.

After transport, each layer steers wind away from excess air mass and
towards depleted neighbours. Divide mass per unit area by hydrostatic
pressure first so a resting slope creates no wind. The response ignores
differences up to 2.5% of the two values' sum. It uses a reduced wave
speed of at most 32 m/s and diffuses wind along each axis. The maximum
change per axis is 0.25 m/s per step, or 0.025 m/s at a fine face
that sees the same regional neighbour for ten steps. Only subsequent
transport moves air and its tracers. This approximation leaves the
hydrostatic pressure used for optics unchanged.

Run `cargo test --locked -p genos-scene crossing_winds` for converging
and diverging winds at both spacings. The test checks local mass and
total air and water for 720 steps in a closed strip.

Set `Forcing::pond_speed_m_s` and `snow_speed_m_s` to move surface stores downhill.
Both default to zero. After vertical exchange and drainage, each grid cell sends
a fraction of each store to its lowest adjacent ground cell. The fraction is speed
times tick duration divided by spacing, capped at one. Equal drops prefer west,
east, north and south in that order. Flats and basins retain their stores.
Each parcel moves at most one cell per tick. The receiver processes it on the next tick.

`WaterFlux::pond_sent_mm` and `snow_sent_mm` track internal transfers in millimetres
of water equivalent. Exclude them from the external runoff budget. Standalone
columns have no neighbours. The map edge and read-only `step_nested` studies
have closed surface boundaries.

`step_refined` compares elevations on both sides of a mission perimeter.
It skips covered regional cells and prefers a same-grid neighbour on equal
drops. Where the lowest regional outlet spans several fine faces, they share
the discharge in proportion to their widths. One regional donor can supply
several sites. The solver takes its discharge once and delivers a tenth after
each fine step. Fine outflow reaches the adjacent regional store after each
fine step. The ratio of cell areas converts depths in both directions.
Fine reports include `incoming_surface_mm` and `outgoing_surface_mm` in
`incoming_mm` and `outgoing_mm`. Count each transfer once.

`optics_between` clips a line at column and layer boundaries. Each segment reports its contribution from aerosols, dust, liquid and ice.
Use `optics_with_sites` for the renderer's aligned, disjoint fine grids.
Supply all sites in upload order and the regional tick. Regional and fine
clocks must describe the same elapsed seconds. Grid zero is the parent and
site numbers start at one. Segment distances run from the original eye
even when a ray leaves a site. Covered parent cells do not contribute
density or leak through neighbour interpolation.

Inside the site edge, blend the upper cloud and its outflow with
the remaining regional neighbours. The blend width is a quarter of the
difference in cell sizes, or 576 m for a 256 m site in a 2,560 m grid.
A cubic smoothstep gives full weight to regional extinction at the
edge and full weight to the site at the inner limit. The lower cloud,
fog and surface response keep their local values. A vertical ray there
must also split at the regional profile heights, including over a clear
site. The shader extends the bounds of those cells to cover the regional
profile for view and sunlight rays.

This query integrates air to the requested range. It extends surface air
below mean terrain, matching the rendered air over a cutting. Test solid
geometry separately. Add aerosol, dust, liquid and ice depths to recover
the total. Fog and cloud split the same liquid and ice into the three
near-ground layers and two elevated layers. Count that water once.

Visible transmission is exp(−optical depth). The droplet radii and the saturation approximation in `column.rs`
are provisional. The wavelength parameter scales aerosol extinction and does not model a complete thermal sensor.

## Inspect the climate around the editor camera

A project can return a cached `preview::ClimateMap` from
`EditorSettings::climate_map`. Genos draws it above the free camera's
gizmos and hides it in Play and asset viewers. Existing projects
return no map by default.

Call `ClimateMap::sample` with the signed detail index under the camera,
the quantity and units, and a function that reads one detail cell. The
project owns the choice of profile and date. Refresh the snapshot when
the camera crosses a cell or the selected data changes. The 25 × 25
cells span 6.4 km with north up. The outline marks the centre cell.
The blue to gold scale spans 0–100 for percentages (unit `%`) and
the valid local readings for other quantities. Pink marks
missing or nonfinite values and stays out of the range calculation.
Use the numerical range when comparing views in different places.

## Networking

- Replicate the grid snapshot, its version and tick plus game-specific forcing events.
- The game server owns the grid.
- Restore a snapshot and replay subsequent forcings for rollback.
- Compare state digests on the same build. Cross-platform bit equality remains unverified.
- A headless server needs no renderer or camera.

Run `cargo test -p genos-scene weather` for closed water balance, saturation, fog, transport, optical depth and replay.

## Inspect a replay

Run these commands from the engine root. Use a fresh output directory for each run.

```sh
mkdir -p genos-debug/weather
cargo run -p genos-weather -- run bank 0 genos-debug/weather/bank
cargo run -p genos-atmosphere -- line genos-debug/weather/bank -50 2 10 150 2 10
cargo run -p genos-atmosphere -- targets 1
cargo run -p genos-weather -- run regional 10 genos-debug/weather/front
cargo run -p genos-weather -- run genos-debug/weather/front 10
cargo run -p genos-weather -- run regional 20
```

The line crosses 100 m of aerosol at 0.01/m. Expect transmission near 0.367879.
The last two results must have the same digest. The fixtures use synthetic weather.
The scene probe uses the checkpoint for position only. The game supplies real climate profiles.

## Refine a mission site

Use `WeatherGrid::layout` for the world origin, dimensions and spacing.
Call `step_refined` once per regional tick with the same ordered sites on all
peers. Merge touching sites first. Each site covers complete regional cells.
The regional solver skips covered cells and closes faces into them. Ten
one-second fine steps exchange air with neighbouring regional columns.
Each transfer debits the donor and credits the receiver by the same mass
after scaling for cell area. A site at the map edge uses the regional ocean
inflow if supplied. The regional grid receives area averages of the fine
surface stores and mass-weighted air after the exchange.

Inspect the fine callback reports for incoming and outgoing water and dust.
Multiply by fine cell area to compare transferred mass. For total storage,
sum the regional columns once after the step. Restore both levels together.
Use `step_nested` only for a one-way study with a read-only regional grid.
Run `cargo test -p genos-scene weather::transport` for the closed front,
partial coverage rejection and checkpoint replay.

## Render a weather snapshot

Call `World::set_weather(Some(&grid))` on the render thread when a new tick
arrives. For nested weather call `World::set_nested_weather(&regional, sites)`.
The upload contains a 48-byte header per grid and 64 bytes per column.
The final four floats give peak visible extinction in the spreading layers.
Each site must replace whole regional cells without overlapping another site.
The renderer accepts at most 128 columns per axis per grid, 32 sites
and 32,000 fine columns. Invalid updates leave the previous upload intact.
Pass `None` to `set_weather` on scene exit.

Each camera ray crosses the XZ cells in order. Within a cell, split the
segment at the five layer boundaries and integrate extinction up to the
nearest visible surface. Extend the lowest layer down to the rendered ground
when the terrain dips below the mean. Zero the covered regional columns
before appending the fine grids. This keeps the deposited water and optical
depth of a fine cell from adding to those of its parent.

### Foreground fog contrast

Check a dark target as well as transmission. A black target in uniform
fog used to receive the full horizon colour weighted by opacity. At
0.1/m that filled 39% of the horizon brightness into a 5 m view, even
though the target distance at 5% transmission was correct.

The view ray now tracks low particle depth separately. Let T be total
transmission and P the opacity of droplets, ice and dust in the lowest
three layers. Reduce the air contribution by 0.9 × P × T times its
source radiance, weighted by the non-cloud share. The 0.9 is a visual
calibration for short paths. The correction vanishes in clear air and
at the opaque limit. It leaves the surface multiplier T, solar shadows,
and CPU sight queries unchanged. Water and glass use the same calculation.

Run `cargo test --locked -p genos-render --test froxel_gpu ground_fog -- --nocapture`.
The black wall at 2, 5, 10 and 30 m measured 4.8%, 17.9%, 42.3% and
90.8% of the 90 m green channel in linear light. These are brightness
measurements. For direct transmission run the `visible_weather` test.

### Night vision through fog

Run `cargo test --locked -p genos-render --test froxel_gpu intensifier_preserves -- --nocapture`.
The 250 m target alternates between black and white. A 100 m bank
separates it from the eye. At fixed exposure the intensifier adds four
stops after the air and lens have attenuated the image. Measure the
green channel in a 5 × 5 patch inside the lens, away from the reticle.

On Lavapipe the plain white target measured 31.04 out of 255. With
night vision its contrast against black fell from 99.16 in clear air
to 3.36 in fog. With the native 4× scope it fell from 97.32 to 0.96.
The check requires less than 5% residual contrast in both views.

### Remote camera in fog

Run `cargo test --locked -p genos-render --test gate_presented monitor_keeps -- --nocapture`.
The remote camera is inside the bank, looking at a dark wall 200 m away
whose top meets the horizon. The observer viewing its display is outside
the bank. The test compares the display with the remote camera drawn
directly at fixed exposure. It samples equal angles above and below
the horizon at 1× and 4×.

On the RTX 4070 and Lavapipe, contrast on the display fell from 163–165
SDR levels in clear air to 114–116 in mist and below 4 in dense fog.
The largest difference between corresponding samples was under 1.1
levels. Disabling `weather_grid` left 143 levels of contrast in the mist
case and failed the check. The comparison excludes cockpit glass,
automatic exposure and differences in sensor pose.

### Ray traversal

For horizontal and rising view rays, stop once the ray clears the highest
air in the whole upload. The regional header includes every nested site's
highest optical top and a metre of rounding margin. Finish the
last cell at its original endpoint to keep the same cloud sample positions.
Descending rays can enter the air from above. Sun rays retain a separate
per-grid limit for cloud shadows. Skip the cloud interpolation stencil when
all neighbouring particle fractions round to zero in the upload. The full
extinction still contributes to visibility.

For the lowest three layers, blend droplet, ice and dust concentrations
between neighbouring centres at the same absolute height. Transition
linearly at 10, 50 and 200 m above each source column. The outer ramps
span 8–12 and 180–220 m. The middle ramp extends 10 to 38 m on each
side of 50 m. This is a visual and sightline heuristic. Wind shear and
exposure broaden the transition. An inversion and low humidity above
the bank limit it. The simulation still transports the original layers.

The CPU splits rays at each source's own knots. The GPU receives the
extra half-width in quarter metres in bits 16–22 of the final column word.
Bit 23 marks sealed ground. Decode it before surface interpolation. The
weather_surface knockout retains the fog width. Check horizontal and
descending rays with `cargo test -p genos-render --test froxel_gpu fog -- --test-threads=1`.

The symmetric ramps preserve the optical depth of 10, 40 and 150 m
of uniform air respectively. The bottom layer continues into cuttings.
The fog diagnostic counts liquid and ice from these three sources,
including the taper above 200 m. This changes optical queries only.

The cutting test places parallel rays a centimetre either side of a
cell face. CPU transmission was 0.68878 and 0.68899. The RTX 4070 and llvmpipe
measured 0.68889 for both rays.

Above 200 m the stored values are layer averages. For a shallow full deck, taper the
particle concentrations to zero at 200 and 3000 m and blend the layers
from 720 to 880 m. The piecewise linear profiles in `CLOUD_KNOTS` have
integrals of 600 and 2200 m. This preserves the vertical optical depth
of each source layer. Leave the water stores, pressure and temperature
unchanged. Convert mixing ratios to concentrations before interpolation.

For deep convection, `Column::cloud_top_m` estimates an optical extension
from the air at 1900 m. Growth increases with rain water from 0.4 to 2 g/kg,
relative humidity from 80 to 100%, temperature from 0 to 15 °C and a
temperature drop of 6 to 12 °C from the lowest centre. Multiply these
four ramps by the available height above the solver, up to 10.24 km
and limited by a nominal 13.24 km above sea level. These thresholds
are game calibration. There is no sounding above the solver.

First fill the missing thickness at a sparse margin. Once the deck is
full, stretch the upper profile about its 720 m lower edge. Divide the
concentration by the stretch to preserve the 2200 m integral. Split CPU
ray segments at the transformed knots. The GPU uses the same profile
and includes the previous and current heights during interpolation.
Dust, aerosol, precipitation and airflow retain their own limits.
`storm_fringe_matches_aircraft_visibility` compares the rendered target
contrast to the CPU path while crossing a growing storm above 4 km.

Once the depth scale goes from two to three, blend the upper deck into a
cubic crown with a triangular base. The base accounts for 590 m of the
2200 m integral. The crown accounts for the remaining 1610 m. This keeps
the lower part wet as the top rounds off.

### Regional storm crowns

On regional grids a small contribution from a tall column could keep
the entire neighbouring sky opaque up to that column's ceiling. For
each sample, interpolate the growth above 3000 m across the four
contributing columns. Exclude parent columns covered by a detailed site
and normalize the remaining weights. Cap each contributing tower at
that growth before computing its density. Each column retains its
own terrain height, vertical water integral and detached outflow.

The cap transitions from the full 10.24 km allowance at 1024 m spacing
to the interpolated growth at 2048 m. On a 100 m grid a hard taper
can compress the visible tip to a few metres across. Fine grids keep
their existing profiles so a ray cannot skip that tip.

The CPU splits a horizontal or sloping crossing near a regional tower
into intervals of at most 32 m horizontally, up to 128 per span.
The scene test `storm_crown_slopes_into_clear_air_without_losing_vertical_depth`
checks three vertical integrals and compares level, climbing and descending
crossings with one-metre samples. At 11.7 km altitude the level crossing
passed 91.55% of the light. Without horizontal refinement the ray missed
the crown and passed 100%.

The GPU refines regional view rays in the upper 2280 m of the occupied
envelope above the ordinary deck. It aims for 80 m per sample and caps
each piece at 32 samples. In `regional_crown_matches_aircraft_visibility_above_the_anvil`
the 850 m crossing on the RTX 4070 transmitted 91.98% against 91.64%
on the CPU. The previous 224 m sampling interval gave 94.08%. The
test also compares seven paths parallel to the edge of the tower.

### Storm outflow

Above the solver, `weather/outflow.rs` redistributes part of the optical
depth from the strongest updrafts. A triangular vertical profile has an
integral equal to its half thickness. Divide the source optical depth
by that thickness and distribute it with normalised horizontal weights.

| Centre above sea level | Half thickness | Maximum share of the source liquid path |
| --- | --- | --- |
| 3.9 km | 1.2 km | 2.4% |
| 5.9 km | 1.35 km | 4.2% |
| 8.1 km | 1.5 km | 6.8% |
| 10.5 km | 1.1 km | 2.3% |

The highest band spreads farther downwind and has a common 11.6 km top.
The storm core can rise above it. As wind increases, the anvil grows
longer downwind and narrower across the wind. The upwind lip extends
less far. On a fine grid each lower band releases between 20% and 100%
of its listed share at full growth. The release varies smoothly with position, so
neighbouring updrafts fill in the spaces between tall columns without
all developing identical shoulders. The highest resolved
wind provides the direction. The elevations and drift distances are
calibrated approximations. The model has no upper wind sounding,
prognostic ice transport or measured tropopause.

The lower lobes have radii of 1,250, 1,400 and 1,450 m. When a radius
fits inside one grid interval, projecting the lobe onto the grid can
create a flat shelf beyond the sloping storm core. Keep that liquid in
the core. Increase the released fraction linearly from zero to the full
amount as the radius spans one to two intervals. The wider anvil keeps
its own water store and spreads at every resolution.

Run `cargo test --locked -p genos-scene --lib regional_flight` to check
the view through the downwind edge on a 2,560 m grid. Before this change
a horizontal 500 m ray at 5,900 m passed only 8.6% of the light. The test
requires over 99.9% transmission there and checks that the anvil still
attenuates light along the same track at 10,500 m.

The highest band also stores suspended water in `Column::anvil_mm`.
A deep tower transfers liquid from its highest resolved layer toward
the listed share with a 90-second time constant. Stored water fills
part of the optical target while the tower is active. As the tower
collapses, the excess drifts with the highest resolved wind and decays
with a 240-second time constant. Both intervals use simulation seconds.
The water budget records the loss to unresolved air in
`WaterFlux::cloud_out_mm`. This water produces no surface rain.
The same transport carries it across coarse and fine grid boundaries.

Set `Forcing::high_cloud_target_mm` to supply a background path of
suspended water from above the model. The default is zero. Below the
convective target the tower supplies the water. Otherwise the store
relaxes toward the larger of the two targets over 240 simulation
seconds. The upper boundary records gains in `WaterFlux::cloud_in_mm`
and losses in `WaterFlux::cloud_out_mm`. Include both in water budgets.
The target is a forcing input. Reconstruct it from the same world
coordinates, weather tick and climate on each peer. Snapshots carry
the resulting water in the existing anvil field. Run
`cargo test -p genos-scene upper_air_supplies_cloud` to check the
water balance and dry surface under a detached layer.

The cache lives for one grid state. Rebuild it on demand after transport
or replacement. Each grid confines outflow to its own bounds, so leave
room around a storm in a review site. The CPU test
`a_mature_tower_spreads_downwind_without_an_extra_water_source` checks
the summed vertical optical depth, a clear gap below the anvil and
invalidation when the storm disappears.

When packing the weather grid, take the altitude limits of occupied
outflow bands in metres above sea level. A column with only the highest
band spans 9400–11600 m, even over raised terrain. Include the ordinary
deck only when its packed particle fraction is nonzero. Expand the
interval across neighbouring columns, overlapping grids and motion
endpoints before skipping empty ray segments. A single interval can
still include clear air between two occupied layers. Check the packed
intervals with `cargo test --locked -p genos-render --lib detached_ice`
and the view through a moving anvil with `storm_fringe` in `froxel_gpu`.

### Shallow cloud edges

At a cloud edge with dry air below, thin the upper droplet and ice profile
around 1900 m above local ground. Where a lower deck forms, move that
centre down to the shared boundary at 800 m. Apply smoothstep to the
lower deck's liquid and ice extinction from zero to 0.001 per metre.
This keeps adjacent wet layers together without pulling isolated ice
down onto dust. The CPU and GPU share an 8-bit weight. Shallow clouds
reuse the tower height byte and interpolate the weight with cloud water
between weather updates.

Estimate coverage from the combined liquid and ice
mixing ratio, with 0.02 g/kg counting as full coverage. Average across
five centres on each axis with weights [1, 2, 3, 2, 1] divided by nine,
clamping at grid edges. The thickness scale runs from 0.25 to 1 with
this average. These are visual calibration choices. Divide concentration
by the scale to conserve the column integral. Dust keeps its original
profile. Dry columns skip this calculation.

At spacings up to 1024 m, interpolate thickness between centres.
Scale the contribution of each centre by its optical depth over
320 m, capped at one. This lets a bank thin gradually into clear air.
On strips too narrow for the five-by-five footprint, normalize by the
occupied weights to preserve the measured cross-section. Cap each
profile at that depth so a taller neighbour no longer projects a flat
shelf over a shorter one. The interpolated cap has a floor of one third
of the full depth. Keep each source's
ground elevation, horizontal falloff and attachment to the lower deck.
Release the cap over the first 160 m of convective growth. For rays
crossing a slope, subdivide the sightline into intervals of at most
16 m. The scene test `fine_cloud_crown_slopes_between_wet_centres`
checks a grazing ray against metre samples and checks the water integral.
The `regional_crown` GPU test checks contrast on either side of that rim.

At regional resolution a second limit varies across the space between
column centres. Each centre counts as fully occupied at a resolved
cloud extinction of 0.0005 per metre. Bilinear coverage limits depth
to 25–100% of a full deck. The limit fades out across the first
160 m of convective growth per occupied fraction. This lets the top
and bottom of a shallow bank converge without compressing a mature
tower again where its horizontal weight falls. The transition from
fine to regional treatment spans grid spacings of 1024–2048 m.
The sightline integrator subdivides oblique and level spans at those
margins as it does near a storm crown. Run the scene test
`regional_bank_rounds_both_shoulders_without_losing_its_water_path`
for the vertical integral and a one-metre reference along a grazing ray.

At a site boundary, sunward probes use the grid at the probe position
and the same edge blend as the viewing ray. A masked regional centre
stores a site offset relative to the regional weather header. Exclude
it from the regional density and renormalize the remaining weights.
Run the `froxel_gpu` tests `regional_bank_lighting`, `regional_crown`
and `regional_storm_lighting` to check boundary brightness, contrast
through the shoulders and the effect of a lateral grid shift.

Cloud margins taper toward the top and bottom. Blend the deck into
a symmetric cubic B-spline as liquid plus ice extinction rises from
0.012 to 0.030 per metre. At a sparse edge, use at least the blend
that rises from zero to one as weighted coverage falls from 4/9 to
2/9. This lets an isolated light cloud fade at its margins while a
continuous deck keeps its plateau. Fade the blend out as thickness goes
from 75% to 100%. Both profiles integrate to 2200 m before compression.
The GPU integrates the spline over the sampled height interval. The CPU
uses three Gauss points for a sloping storm ray because the product
of bilinear horizontal weights and a cubic profile can have degree five.
On grids up to 1024 m spacing, the sparse blend also changes the
horizontal weights of upper liquid and ice. Replace each linear weight
w by w²(3 − 2w) along each axis at full blend. This reduces density
near clear corners and preserves the area under each tent. Sampling at
three quarters of a cell gives 5/32 of peak density along that axis.
The product of three cubic profiles needs five Gauss points on oblique
rays. Dust, the lower layers and detached outflow retain linear weights.
The scene test `sparse_cloud_shoulders` checks the horizontal and
diagonal integrals. The GPU test `storm_fringe` checks wall contrast
three quarters of a cell from a cloud centre.

Run the scene tests `a_small_cloud` and `a_dense_storm` to check vertical depth and split
diagonal queries. The render test `storm_fringe` measures the difference
between a white and black wall to cancel the light added by the cloud.
Comparing a single wall with a fully opaque cloud would mismeasure
transmission because cloud brightness varies with optical depth.

Run `cargo test --locked -p genos-render --test froxel_gpu storm_fringe -- --nocapture`
to compare aircraft visibility with the centre pixel looking level, up and
down. Each sloping ray climbs or drops 128 m over 400 m horizontally.
The storm centre is 125 m from the eye. Keeping the wall 275 m beyond
that centre avoids a filtered cloud shadow on the receiver, which would
also dim the measured light.

The shader already averages density over altitude. On a diagonal ray the
horizontal blend changes across that same height interval. For upper clouds,
use four samples when the occupied part crosses more than 4 m vertically
and a tenth of a cell horizontally. Long segments still split at cell
centres. For upper cloud spans longer than 350 m, camera rays sample
each nonempty piece at its own rate, aiming for one midpoint every 224 m
with two to twelve samples per piece. Above the lower layers, skip
the rest of an opaque span once less than one ten-millionth of the light
gets through. The largest absolute transmission error across the twelve dense storm rays
fell from 0.01280 to 0.00402 on an RTX 4070. Lavapipe also stayed below
0.00402. The check also samples six rays through a lighter isolated
cloud at 0.02 g/kg. All eighteen rays must stay within 0.01.

CPU sight rays split at the shifted knots too. For the GPU, the last
two bytes of the particle fraction word hold the scale and the dust
share of upper particle extinction as normalized bytes. Camera and sun
rays use both values. The original bounds remain conservative. In the
sloped ice test the ray below the edge transmitted 100% on both paths.
Lowering the hillside by 300 m gave 43.77% on CPU and 43.73% on RTX 4070.

Sample each neighbouring profile at the same absolute altitude before
blending. Choosing one ground height for all four profiles made a level
sight line jump from full density to clear at a cell face. The 45° slope
test measured 0.417 transmission just downhill. With the fix it measured
0.64576 on both sides against CPU results of 0.64564 and 0.64575.

Beside a fine site, discard any regional sample covered by the site
and divide the remaining weights by their sum. Substituting the current
cell for the missing weight made fog jump each time the viewer crossed
a regional cell face parallel to the site. The CPU sight query, GPU view
ray and solar filter all use the remaining regional samples. This keeps
the gradient along the edge. It does not guarantee that the two grids
agree when a ray crosses into the site.

The CPU splits rays at centres, faces and contributing profile knots.
Two Gauss points integrate the product of the linear vertical profile
and bilinear horizontal weights on each interval. The GPU integrates
the vertical ramps and approximates the horizontal weights at midpoints.
Clip the particle interval to the neighbourhood altitude bounds before
choosing horizontal samples. Multiply each result by its fraction of
the original interval. Aerosols still use the entire interval. Horizontal
spans longer than half a cell use two samples over the clipped interval.
Shorter spans use one. For a view ray reaching the low layers, use four
samples when the clipped segment covers more than 32 m vertically and
one tenth of a cell horizontally. When an occupied interval exceeds
350 m and reaches above 720 m relative to the cell, split the view
at both horizontal centre lines. Take two samples per nonempty piece
(up to six). This catches rays grazing the corner of a storm, where a
uniform pair of samples could miss all contributions from a neighbour.
Solar rays retain their original count.
A steep gradient can still produce differences
when several low and high layers share one bound.

Run `cargo test --locked -p genos-render --test froxel_gpu descending_across -- --nocapture`.
A 45° descending ray ends at a wall 6 m above ground. Move a 256 m
weather grid along the ray to put the lower fog layer at five offsets.
At −40 m the old midpoint estimate transmitted 65.93% against the CPU
reference of 63.29%. After clipping, the RTX 4070 gave 63.84%.
The maximum absolute difference over all five offsets was 0.00553.
With a broader fog top the two-sample estimate missed by 0.01494 at
−40 m. Refining the steep rays reduced the largest difference across
the stable and mixed banks to 0.00060. At 65 m above ground, horizontal
rays through stable, adjoining and mixed columns transmitted 1.000,
0.845 and 0.711 on the GPU against 1.000, 0.845 and 0.714 on the CPU.
An experiment with up to eight vertical samples reduced the error to
0.00029 but still showed a stepped outline at the edge of a bank viewed
from 813 m above ground.

The existing live word now stores outward-rounded minimum and maximum
altitudes for the 3 × 3 neighbourhood in metres, each biased by 32768.
Zero marks a masked parent, one an empty neighbourhood and two an
unbounded lookup. A zero lower half extends to any depth below ground.
Skip particles outside the bounds. Retain local aerosol extinction. Each grid clamps at its own boundaries.

Use `WeatherGrid::solar_path` for a CPU reference ray from a receiver
toward the sun. Pass the regional tick and the disjoint site grids at
the same simulation time. The ray ends at the regional boundary or the
highest layer ceiling, whichever it reaches first. It reports droplet,
ice and dust depth and their combined transmission. It excludes clear
air, the procedural cloud override, terrain and structures. Below the
horizon the query returns `None`. The GPU also filters the solar footprint,
so compare uniform interiors directly and check edge averages separately.

Run `cargo test --locked -p genos-scene sunlight_crosses_a_site`.
The 45° ray in this check starts outside a fine site and travels 100 m
horizontally through it before leaving the map. Clear air alone must
return unit transmission, even with an aerosol density of 0.01 per metre.

Run `cargo test --locked -p genos-scene normalized_sun_reaches_each_map_edge`
to check the four exit directions. A normalized 45° ray travelling
448 m horizontally used to round past the boundary and return no sample.
Clamp the reconstructed endpoint to the intersected edges before
splitting the ray into intervals. The full distance is still 448√2 m.

Direct sun rays traverse the same five layers from the receiver toward
the sun. Each layer stores the fraction of extinction due to droplets,
ice and dust as a normalized 16-bit value. Clear-air extinction already
contributes to sunlight in the sky model. The shadow trace ends at the
highest participating layer for that grid. The camera uses the full
extinction, including aerosols, at float precision. Water samples the
resident scene buffer and fades into the already composited background
as transmission falls. This last mix is in display space.

Run `cargo test --locked -p genos-render --test gate_presented cloud_shadow_follows_a_slope -- --nocapture`.
The cloud travels in 32 m steps along the solar azimuth. At 45° the
shadow should shift 128 m between points 32 m and 160 m up the slope.
The CPU computes the centre of the shadow from transmission. The GPU
check uses the loss of linear direct light at the same points. Both
Low and High measured a 127.74 m shift on an RTX 4070. Each centre
was within 0.76 m of the CPU reference. The largest change between
presented frames was 12 levels of green out of 255. The test rejects
a missing shadow even if all frames have identical brightness.

The surface keeps all free water in `pond_mm` for mass conservation.
`Surface::standing_mm` excludes the initial 0.2 mm film. Infiltration
ramps up with contact over that first film. Drainage increases with head
up to the configured rate at 2 mm. The two `paving_mm` values forecast
plain and drained hard surfaces at 0.15 and 0.75 of that rate. They use the
same exposed rain and evaporative demand, with no soil intake and a 12 mm
liquid overflow limit. Each has a matching frozen store in
`paving_ice_mm`. Snow melts first. Both surfaces receive that meltwater
and use the remaining heat to thaw their own ice. Frozen water cannot
drain or evaporate. These stores describe alternative materials within a cell and
are excluded from the column mass balance. Snapshots with nonzero paving
use GWTHR003 or later. Suspended anvil water needs GWTHR004 or later.
GWTHR005 adds two 64-bit frozen depths per column when any paving has ice.
Older snapshots load missing stores as zero.

`World::set_weather_with_runoff` accepts an optional `RunoffPatch`.
Its geometry comes from metre-spaced support heights and collision material
labels. A node such as `bridge.drain=70.asphalt.deck` specifies 70% drain
capacity. A material name can also include a separate `drain=70` word.
The patch resolves eight simultaneous downhill transfers by hydraulic head.
It retains the wet film even on a steep grade. The outer eight cells
isolate the visible interior from the patch boundary. A height comparison
keeps water below a bridge from appearing on the bridge.

Outside the survey, opaque glTF nodes labelled `.asphalt` or `.pavement`
(including a trailing `.ground` or `.deck`) sample the weather column under
the road. The first word of the material name supplies a fallback. Both
collision and drawing use `PbrMaterial::drain_percent`. A node overrides
the material. The draw stores a drain fraction in the negative range of
the alpha cutoff word, which opaque pavement leaves unused. Positive
cutoffs still select alpha masks.

The low eight bits of the regional site count hold the grid count. The
upper 24 bits locate an optional surface header in 16-byte words relative
to `weather_at`. The first three words hold the runoff origin and side
length. A zero side means there is no local survey. The last word locates
a table of plain and drained paving depths relative to `weather_at`.
A zero offset means all paving is dry. Each 64-byte column has four square-root
encoded bytes covering 0–10 mm, with gaps for nested grid headers.
The two liquid depths precede the two frozen depths. Decode the depths
before mixing them by drain capacity, then
evaluate the film response. The local survey still resolves downhill flow.

Run `cargo test --locked -p genos-render --test froxel_gpu weather_surface -- --test-threads=1`
to compare films, standing water, a lower support, sheltered geometry,
and plain, partially drained and fully drained pavement outside the survey.
The slope check rotates a pavement panel, lamp and camera together at
fixed exposure. It compares dry pavement, a 0.2 mm film, 12 mm of water
and 12 mm of snow water equivalent. Set `GENOS_SLOPE_OUT` to an existing
directory to save 192 × 128 BGRA8 frames named
`slope-{degrees}-{water_mm}-{snow_mm}.bgra`.

On the RTX 4070 and Lavapipe, changing film to flood shifted mean display
luma by 21.5 codes on flat pavement and less than 0.3 at 30°, 60° and
80°. Snow brightened the panel by about 39 codes at 30°, 31–32 at 60°
and 5 at 80°. Disabling `weather_surface` removed the film response and
failed the check. This measures shading at equal stored depths. The
separate `genos-scene` tests under `weather::runoff` check movement of
liquid water into hollows and conservation across that redistribution.

Wetness, interception, ice and snow use normalized eight-bit surface channels.
The shader evaluates wetness at each neighbouring cell centre using that
cell's saturation curve. It then interpolates surface responses and
renormalizes the weights after excluding covered parent cells. Sampling
clamps at the edge of each grid. The GPU test slides a wet boundary
40 cm across a fixed floor patch and checks both the transition and the
contrast at the dry and saturated endpoints.
The cone reflection pass also shades exposed wet meshes. It uses the
surface water and porosity to estimate film coverage, reaching full
coverage on pooled water. Four bits in the shading normal (two low bits
per octahedral coordinate) carry that fraction when weather is present.
The normal therefore has 14 bits per coordinate. Dry scenes with no
weather keep all 16 bits. The material keeps its authored metallic value
apart from the existing snow and ice or pool adjustments.

The water share uses a neutral normal-incidence reflectance of 0.02037
and the existing GGX highlight and environment cone. It needs cone
specular enabled. It adds no new render pass, but each sufficiently
smooth wet pixel can require another cone trace. Check the cost in a
street with pooled water. The `cone_specular` test compares a nonmetal
mesh under dry and flooded conditions and toggles the reflection pass.
The simple floor without the mesh produced no specular rays in this test.

Run the reflection check without a preset override. A forced High preset
can turn reflections back on during the disabled draw. In that case the
metal panel reports 4,800 cones in both draws and the comparison fails.

```sh
env -u GENOS_LIGHTING_PRESET -u GENOS_GI2_PRESET cargo test --locked -p genos-render --test cone_specular -- --nocapture --test-threads=1
```

For a wet street capture use `--performance-profile` in the editor and
compare `CONE_MS specular` separately from `GPU_MS reflections`. The
former includes wet ground. Check the whole GPU frame alongside it.

Roof checks use the scene ceiling and an upward occlusion trace. With lighting
active, the renderer also traces the landscape triangle tree from above on
a 64 m square around the camera. Each 25 cm sample stores the top plane so
that a pitched panel can receive rain while the floor stays dry. The map
moves in 8 m steps and refreshes when the mesh field changes. It uses 1 MiB
of spare scene storage beside the sunlight map. If either allocation would
overlap scene data, the renderer skips the mesh shelter map.

The mesh check covers vertical gaps over 4 cm through 32 m. Narrow gaps
and overhangs can fall between samples. Only the highest hit within the
96 m vertical scan counts, so a tall canopy can hide a lower roof.
The simulation retains one unquantized surface store per column. Shelter
changes the rendered response, without changing that store.
The GPU check compares a floor in the open, under a scene ceiling, under
a mesh roof and in the open again after removing the mesh.

## Light and clouds

An `atmosphere` scene line specifies the clear-air extinction per km.
A zero setting preserves legacy sunlight. With air enabled, the scene
samples a 257 by 33 table of solar elevation sine and aerosol loading.
The beam crosses two exponential layers around the terrain sphere.
Molecules have an 8 km scale height and aerosols have a 350 m scale
height. The table normalizes both paths against the vertical column.
An independent 65,536-step ray to 120 km checks direct RGB transmission
at 5°, 20° and 60° elevation for three aerosol loads. The test allows
0.003 absolute error per channel.

Eight approximate scattering orders supply hemispheric fill. The unit
reference uses the same model with 64 orders. This measures interpolation
and truncation error only. A separate directional sky shader supplies the
disk and forward scattering for the view and reflected rays.

The directional sky uses the molecular and aerosol columns remaining
above the camera or reflection point. At 10° above the horizon, the
molecular blend gives the horizon colour 11% weight. The previous 46%
left a grey band behind low roofs. The blend still gives the horizon
colour full weight at level view. Aerosol loading and cloud cover can
still obscure the blue sky.

The narrow halo fades faster with altitude than the broad molecular
glow. For downward views the shader blends back to valley lighting
over the first 0.08 of vertical direction below the horizon.
This is an approximation for descending
rays. Moving the observer leaves world irradiance unchanged.

The `froxel_gpu` daylight test reads linear RGB before exposure near
the horizon, near the zenith and 3° above the sun. It integrates slant
and vertical columns independently and sums the diffuse series in
closed form. The 108 samples span four heights, three aerosol loads
and three sun elevations. The 0.003 channel tolerance checks the
numerics of the authored angular model. It does not establish how
closely that model matches a measured sky.

A `clouds` scene line specifies X and Z offsets in metres, base altitude
in metres and fractional cover. The shader samples a 360 m layer with
four light steps. View intervals start at 28 m and grow by 12.5% up
to the 60 km limit, with a maximum of 49 steps. All rays share the same
distance intervals measured from the shortest distance to the layer.
The shader skips intervals before entry and stops at the surface, layer
exit or 0.8% transmission. Shadows use the same profile.

Run `cargo test --locked -p genos-render --test froxel_gpu cloud_height -- --nocapture`
to check horizontal banding inside the layer. At 1,241 m, distributing
samples by exit distance put the first horizontal sample 1.5 km away.
The peak deviation of a row from its neighbours in scene-linear green
fell from 0.180 to 0.0155 on Lavapipe.

This optional procedural layer adds extinction outside the simulation.
Set cover to zero for a gameplay comparison. In this mode the grid alone
determines cloud transmission. The view and water reflections
accumulate the scattering contribution of each segment from near to far.
A masked parent cell points to the child grid. Walk the child to its exit
before continuing through the parent. The two grids can round the same
crossing to different distances. Remember the last child and skip its
remaining masked cells when resuming the parent. A straight ray can only
cross a rectangular site once. The `opaque_cloud_hides_the_far_bank_as_well_as_the_wall`
test puts clear air in a patch near row 75 and checks that the distant
cloud looks the same with or without the patch.

The `weather_ceiling_includes_high_sites_and_allows_descent` test places the
eye 6 m above the regional atmosphere. An upward ray must cross the 100 m
bank in a raised site. A downward ray must see the same bank even at the
lower elevation. The test compares wall transmission with the exponential
of the negative optical depth within 0.01. Disabling `weather_grid` removes
the contrast between clear and opaque views.

Run the GPU tests separately on machines with limited memory. In one
combined software Vulkan run the last two tests failed with less than
121 MB of reported budget. All ten passed in fresh processes.

```sh
export VK_DRIVER_FILES=/usr/share/vulkan/icd.d/lvp_icd.json LP_NUM_THREADS=3
cargo test --locked -p genos-render --test froxel_gpu -- --list |
    sed -n 's/: test$//p' | while read -r name; do
        cargo test --locked -p genos-render --test froxel_gpu -- "$name" --exact || exit 1
    done
```

Weight scattered light by the transmission from the eye to the segment.
For a horizontal ray, mix elevated condensate and the remaining extinction
by optical depth. As the vertical span of the segment grows from 0 to
40 m (the width of the fog shoulder), blend toward two ordered layers.
On ascent, attenuate the elevated source by the foreground bank. On descent,
the elevated source comes first. This approximates the scattering colour
when aerosol overlaps a cloud. It leaves total extinction unchanged.
Solar transmission depends on the sum of the optical depths, so it can
visit the grids in storage order.

### Follow the sun in the editor

A weather refresh can change the direction of a light, the time and
the sky while a user drags the camera. Genos keeps the object list in
place during this update. Runtime snapshots share a second revision
until a write touches the object store outside the light accessor.
The editor also checks the floor, light handles, positions and colours
before reusing its rows. The ordinary scene revision still changes
when the sun moves. Explicit document updates still rebuild the rows
because their overrides can rename an object independently of the scene.

Run `cargo test --locked -p genos-editor-dock -- weather_keeps_an_orbit_drag embedded_inspection_survives`
to check camera motion through a sun update, a colour edit, deletion
of the selection and a rename in an embedded document.

### Check reflected sunlight while terrain visibility builds

The initial terrain field traces 64 visibility pairs per surface in 16
batches. The first batch writes direct irradiance. Each subsequent batch
adds links and repeats seven exchanges and two filter passes. Those passes
leave the direct slot intact. A fresh field, a change to the geometry or
a lighting update still triggers the direct pass. This includes a cloud
crossing the sun path while the links are incomplete.

Run the presented-frame test on a Vulkan device in a Wayland session.

```sh
cargo test --locked -p genos-render --test gate_presented \
  landscape_cloud_changes_during_initial_visibility_tracing -- --exact --nocapture
```

The test starts as soon as the field becomes resident, moves a cloud
over the ground and clears it again. It samples reflected red light on a
wall after each change and on the following frame. The `weather_shadows`
knockout removes the expected drop. To measure the cost with
`--performance-profile`, align runs at the first `CONE_MS` row with
`light=` after `startup_direct`. Sum the first 16 light intervals and
check the next interval for deferred work. The field becomes resident
at different frame numbers depending on loading time.

### Animate cloud transport between updates

Call `World::set_cloud_phase(tick, fraction)` after the weather upload and
on every intervening draw. Use the regional tick and the elapsed fraction
of its real interval. A newly received field is the destination. Each
frame interpolates the upper two layers from the previous field before
the camera, reflection and sunlight rays integrate optical depth. The
renderer retains the union of the two altitude bounds during the move.
Low fog, runoff and the simulation stay on their current tick. The
display can therefore trail gameplay visibility by one weather interval.

The first field, a changed grid layout and skipped ticks display immediately.
Call `World::reset_cloud_motion()` on a camera cut or session change.
Replacing the runoff patch alone keeps the current transition. With
`GENOS_SCENE_DELTA=1`, look for `cloud_motion phase=` and the count of
changes. A fixed sun used to leave reflected light unchanged through the
entire transition. The bounce cache now refreshes at 32 intervals per
tick. Direct light uses the current frame.

Run these checks with `cargo test --locked -p genos-render` and the arguments below.

- `--lib transported_cloud_moves` checks the centre of the cloud at 60 Hz over two 64 m advances.
- `--test froxel_gpu cloud_motion` compares the moon and a sunlit wall with five independent static fields.
- `--test gate_presented cloud_over_the_floor` checks reflected light at
  17 positions with the sun fixed. It then advances by half that distance
  and checks all four frames at each of 33 positions against the full solves.

### Light inside a simulated bank

When a nested field contains elevated condensate, Genos adds a periodic
64³ Perlin–Worley volume to the scene buffer ahead of the shadow headers.
It costs 256 KiB. The world generates the bytes once per process. A
negative coverage value in the GPU uniform selects this field. An authored
cloud sheet still uses positive coverage. The single-grid `set_weather`
path remains the uniform reference.

Camera, glass and water rays accumulate light front to back. In a dense
bank the shader places the light probe at the average distance of the
scattering visible to the eye. Each slice contributes according to the
light it scatters and the transmission through all nearer slices.
Otherwise water hidden behind an opaque face can move the probe and
leave a bright stripe wherever a ray crosses a column boundary.

Fine grids keep the centre of extinction for thin wisps and blend to
the visible position as transmission falls from 10% to 1%. Regional
grids use the visible position even for thin cloud. When a column
boundary divides one surface, the shader combines nearby contributions
before lighting them. The blend fades between 384 and 960 m of separation.
Both regional adjustments ramp in over grid spacings of 1024 to 2048 m.
Run `regional_storm_lighting_survives_a_lateral_grid_shift` to check
the brightness of a fixed storm as column boundaries move past the eye.
The test shifts a 2560 m grid in 21 positions. On the RTX 4070 the
range in scene-linear green fell from 0.0786 to 0.0059. A coarser
384 m sample interval produced a range of 0.0210, above the 0.01 limit.

A wisp in front of a distant tower must fade across the tower without
dragging the sampled position across kilometres of clear sky. The
shader estimates optical depth along the next 1440 m toward the sun.
It samples the current grid at 80, 440 and 1080 m, weighting the samples
by 160, 560 and 720 m. Separating the first two probes by 360 m along
the solar ray reduces vertical stripes on a sunlit coastal bank.
The estimate stops at the grid boundary and
uses the upper cloud profile and its outflow. Direct light decays
exponentially. A slower rational falloff approximates diffuse light
scattered into shadow. Two scales of wind-driven noise modulate the
exposed light. Contributions below 0.001 retain the base scattering
without extra noise reads. This local approximation affects colour only.
The full sight line and projected shadow still use integrated extinction.

The mean wind of
the upper regional layer moves the texture. Two overlapping 120-second
cycles limit stretching as this wind changes. This approximates local
motion where winds differ across the region.

The texture varies the scattered light. The optical depth, ground shadow
and gameplay visibility still come from the transported columns. The
texture cannot add a cloud above the grid ceiling or open a hole through
an opaque bank. Cloud shadows retain the resolution of the solar grid.

Run `cargo test --locked -p genos-render --lib cloud_tile` to check the
tile boundaries and distribution. Use `cargo test --locked -p genos-render
--test froxel_gpu high_cloud_detail -- --nocapture` for a fixed observer.
The second test compares a uniform field with the textured field and checks
20 intervals of motion, including the handover to the following tick.
It also thickens a foreground cloud in 16 steps with a fixed cloud
about 10 km behind it. Total colour variation during the fade must stay
below twice the difference between the first and last images.

## Temporal filtering

Call `World::mark_transient_mesh(index)` after submitting a new set of rain
or snow vertices. The marker belongs to that object slot and vertex
allocation. Replacing the mesh ends its lifetime. Both raster paths write
the transient ID into the motion field. The built-in temporal filter uses
the current colour of these pixels. At a stationary camera it can preserve
the last background for one frame, so moving flakes uncover the same dim
surface without restarting the dither. Longer coverage or camera motion
discards the obscured sample. Two unused bits above RGB10 carry the flags.

The marker also keeps short-lived meshes out of speculative geometry
uploads. A new runtime shape still uses the normal cluster, vertex and
index buffers for drawing. Its spans enter the deferred free list on
submission and become reusable three frames later. An existing persistent
entry with the same content remains cached. Replacing the effect with
an ordinary mesh restores normal caching in the same slot.

For a stationary snowfall check, compare `pool_cl` and `pool_mb` on
`NANITE_MS` rows once background streaming settles. A moving camera also
loads terrain and can increase both counters. Use `peak_live_bytes` from
the shutdown record to include short-lived buffer copies between samples.

Changing the packed weather field resets temporal accumulation on the next
frame. Identical uploads keep the previous samples. A failed submission
leaves the last presented field as the reference. Camera cuts and changes
of at least two metres per frame also reset history. Native upscalers
receive the frame reset signal. The per-pixel test covers built-in TAA.

Run these tests from the engine root.

```sh
cargo test --locked -p genos-render --test gate_presented transient_snow -- --nocapture
cargo test --locked -p genos-render --lib changing_effect_mesh
cargo test --locked -p genos-render --test froxel_gpu temporal_history -- --nocapture
```

The first test moves a bright flake across a dim panel and then changes
the panel while covered. The uncovered area must return within one display
code of the background on the first frame. The second test switches a
fog bank in and out in front of a wall 250 m away. It compares each first
frame to a fresh resolve at fixed exposure. The corresponding knockout
guards are `transient_history` and `weather_history`.

## Reproduce the render checks

Run `cargo test --locked -p genos-render --test froxel_gpu -- --test-threads=1 --nocapture`.
The wall test measures uniform extinction at two distances. The nested test
places a fine bank over an opaque parent and compares transmission against
the CPU. The surface check compares dry, wet, sheltered and snowy geometry.
The shadow check lights a wall with a 45° sun through an elevated cloud.
Moving the cloud clears the lower receiver while the higher one stays in
shadow. Compare the ratio against the CPU integral on the sunlight path.
Use an odd image size so the middle ray hits the wall at camera height.
At a grid origin of −900 m the sun ray clips the transition. The old hard
edge gave unit transmission. The new GPU ratio was 0.8210 against 0.8208
from the CPU. The test fails with `GENOS_KNOCKOUT=weather_shadows` and
the `knockout` feature.

For sunlight, average particle density over a square one cell
wide, capped at 256 m. At each ray sample integrate the triangular
weights in both horizontal directions. Their product needs at most
nine column profiles. For sparse upper clouds, integrate the cubic
weights over the same footprint with the primitive t³(1 − t/2).
The corresponding averages across three cell centres are 3/32,
13/16 and 3/32 for a one-cell footprint. This smooths the slope where the sample passes
a column centre. The view still uses the unfiltered field. This
approximates the shadow by averaging density before exponentiation.

The transverse test in `cloud_shadow_tracks_receiver_height_and_matches_the_air_column`
uses three 100 m columns with a wet centre and dry neighbours. At their
centres a box average gives 1/8, 3/4 and 1/8 of the central optical
depth. The measured transmissions were 0.88930, 0.49262 and 0.88930
against 0.88898, 0.49357 and 0.88898.

### Measure the cost of weather projections

Set `GENOS_GPU_TIMES=1` for per-frame results. Each `GPU_MS` row includes
three intervals within `setup`, in milliseconds. The performance profile
records the same fields. Match results to submissions two frames earlier.

| Field | GPU work |
| --- | --- |
| `weather_sky` | Regional sky, plus any grids for glass and both legs of the sea reflection |
| `weather_shelter` | Rain shelter above the camera neighbourhood |
| `weather_shadow` | Sun transmission for ground and elevated receivers |

Sum these fields per frame before computing percentiles. Adding them to
`setup` or `frame` would count them twice. Shared scene uploads precede
these intervals. Other work such as tracing fog in the lighting pass and
drawing drops still contributes to the frame. Cached or absent maps have
back-to-back timestamps and can report a small nonzero interval.
Use `GENOS_SCENE_DELTA=1` to check map ages and shelter rebuilds.

### Reuse projected sunlight

The resident scene stores 128 × 128 filtered transmissions on a 64 m
lattice. Each cell uses one 16-byte word in the last 256 KiB of the existing
scene allocation. Only the graphics upload sets the two header words
before the weather field. Async lighting and offline scene copies keep
them zero and trace directly. A scene that needs the space for its own
data, a weather upload under 4 KiB or a sun below 0.2 vertical cosine
also uses direct rays.

`weather_shadow.comp` traces toward the sun from a horizontal plane.
Each receiver projects back to this plane along the same sun direction.
Bilinear interpolation needs four valid texels. Each texel checks the full
vertical span of its band. If particle optical depth along that section
exceeds 0.001, trace the receiver's ray directly. This preserves the light
above a slope inside fog. The direct trace also handles receivers outside
the map or the altitude bands and rays toward another light.

From −16 m to just below 1024 m camera altitude the map covers receivers
between −16 and 112 m. Elsewhere the first channel covers the camera's
128 m altitude band. At 1024 m and above, the second channel retains the
coastal projection. The remaining two channels each cover 384 m, one
immediately below the camera band and one immediately above. Each starts
at its own lower plane. This costs extra rays on rebuilds and lets nearby
slopes reuse the projection without increasing the allocation.

Run `cargo test --locked -p genos-render --test froxel_gpu projected_sunlight_matches -- --nocapture`
to compare a wall at 1800 m from cameras at 1536 and 2048 m. The small
grid forces direct tracing. The larger grid allows projection. The test
requires the two brightness measurements to agree within 2% under an
elevated cloud and in fog.

The origin moves in 256 m increments and stays on the world lattice.
A changed origin, sun or weather field replaces the map before the next
draw. `Renderer::weather_shadow_age` returns zero on a rebuild, counts
reused frames and returns `None` when disabled. `GENOS_SCENE_DELTA=1`
logs the age, side and spacing.

Run `cargo test --locked -p genos-render --test froxel_gpu projected_sunlight -- --nocapture`.
The tiled and direct wall measurements must agree within 2% across a
camera shift, sun change, bank replacement and two heights in and
above fog. Check the frame ages alongside the readings.

The climb test keeps the wall receiver at 32 m and moves the camera
through 1023, 1024, 1200 and 3300 m. The sun crosses a bank outside
the camera ray. The shadow must stay within 0.01 transmission of the
first view. Disabling `weather_shadows` must remove the contrast.
Uniform cloud and fog fixtures also compare the cached view with the
single-column direct trace at each height.

The same test sweeps a straight cloud front through 33 positions at
16 m intervals. It checks a receiver on a lattice line and another
32 m east, halfway between lines. The wet fraction follows the
area under a linear density ramp within a 256 m footprint. Raise the
fully shaded transmission to that fraction to predict each reading.
Transmission must fall monotonically within 0.001 and stay within 0.02
of the prediction. On Lavapipe and the RTX 4070 the largest absolute
error across the two sweeps was 0.01695.
Disabling `weather_shadows` removes the initial contrast between clear
and shaded. This checks one flat deck and a fixed sun angle.

The four projection checks use a 192 m wide wall at 1,800 m for
their daytime readings. Its height still covers the 500 m receiver.
Building the lighting field for the previous 1,440 m wide wall during
cold shader compilation exceeded a 14 GiB process limit. Run the
`projected_sunlight_reuses`, `projected_cloud_centroid`,
`cloud_shadow_tracks` and `projected_sunlight_follow` filters separately
to release the Vulkan device between tests. With two CPU cores and
the narrower wall, the RTX 4070 test run peaked at 9.8 GiB of host
memory. This measures the test process group, including compilation.

Run `cargo test --locked -p genos-render --test froxel_gpu projected_cloud_centroid -- --nocapture`
for the projected position. The sheet begins 1 km above the receiver.
At 45° its base projects 1 km away. Scan at 32 m intervals and weight
each sample by the lost fraction of direct light. The finite thickness
moves the centroid beyond the base. Compare a single column traced
directly with the same 96 m square divided into 100 columns to activate
the 64 m shadow grid.

On the RTX 4070 and Lavapipe the ground offset was 1,023.59 m on the
CPU, 1,023.66 m on the direct GPU path and 1,023.77 m on the grid.
Moving the camera back 125 m and then 256 m preserved all three values
across the grid origin change. Raising the receiver by 300 m reduced
the two GPU offsets to 723.66 m.

The knockout script registers weather_grid, weather_surface, weather_shadows and fog_depth
guards. For visual comparisons use the game launcher's Hill Drive controls.

Run `cargo test --locked -p genos-render --test gate_presented cloud_over_the_floor -- --nocapture`
to check reflected sunlight. Warm each lighting setup once. Sample every
presented frame for 16 frames after moving the cloud. The red channel
on the wall changed from 121 to 55 on the first shaded frame and returned
to 121 on the first clear frame. Diffuse skylight alone stayed at 55.
A local lamp measured 191 in the direct view throughout the pass.
Disabling weather shadows left all three sunlit readings at 121.

Translate a thinner cloud in 32 m steps across the floor over 49 draws.
The RTX 4070 and llvmpipe both gave 121 → 79 → 121 with no step larger
than four levels. The gate allows eight levels per step and five between
symmetric positions. This isolates light transport from weather evolution.

The renderer hashes the packed field at upload time. Changing it refreshes
the bounce field while preserving the geometry used for shadow rays.

The local landscape grid can link 65,532 surfaces. Above that limit,
scenes without a weather grid keep the original box of complete rows.
With a weather grid, the renderer keeps the nearest complete spherical
shells and blends them by distance from the eye. This prevents the
blend from crossing a stationary receiver when a new grid arrives.
The seventh header word records the box inset as a negative distance,
the sphere radius as a positive distance or zero for an untrimmed grid.
The shader reads this value from the resident grid during a replacement.
Attaching or removing weather invalidates local geometry once. Changing
the weather values leaves both local and distant geometry keys intact.

Run `cargo test --locked -p genos-render --lib cone_field::ground::tests`.
The crowded grid check inspects the retained coordinates and header in
both modes. The weather change check exercises enable, a new cloud and
disable on the same world. Verify the blend in motion with the Assault
Element doorway walk and compare disabled views with matching terrain.

The landscape stores one row of first hits per ray pair. Each row
contains a word per surface, in receiver order. Neighbouring lanes read
adjacent words in each of the seven exchanges. Initial tracing and
replacement tracing use the same layout, including distant regions that
use only half the pairs. The allocation and the accumulation order within
each receiver stay the same.

To check a change to this layout, run the wall test on both builds and
capture every presented frame. The two Lavapipe runs produced the same
68 successive images byte for byte after collapsing consecutive copies
of an unchanged image. One warm-up repeated an identical frame 66 times
and the other 65. Keep the wall test's frame-by-frame assertions after
each cloud or lamp change. Collapsing repeats alone cannot test latency.

After a complete landscape relight, a change to sunlight or weather can
reuse the point lamps’ reflected contribution at each resident surface.
Stage 12 retraces the suns and uses the same seven exchanges and two
filters as a full solve. A separate row after the eight-word records
stores the packed lamp sums at four extra bytes per surface. A replacement
field can keep these sums across a solar turn if the lamp and blocker
keys still match for both new and retained regions.

For a weather-driven sun above 11.54° elevation at both samples, a turn
under 0.12° with otherwise unchanged lighting can run one stage per
submitted frame. Direct shadows follow the new direction immediately.
The landscape keeps the previous reflected light until the tenth frame
publishes the final filter.

With the same sun elevation constraint and a fixed direction, advancing
one cloud interval (1/32 of a tick) splits the direct rays for reflected
light across four frames. Each frame samples the current cloud over its
share of the surfaces. The fourth frame runs all seven exchanges and both
filters. Until then the viewer sees the previous filtered result. Direct
shadows on visible surfaces continue to follow the cloud every frame.

Moving blockers invalidate the stored lamp sum. Each affected batch
traces its own lamp rays and leaves the sum invalid until a complete
direct pass. The Daran test case updates more than 120 moving casters
every frame. Requiring valid lamp sums for the entire cloud update
forced all the work into one frame there. Splitting only the exchanges
also left the expensive direct rays together.

Low sun, a skipped cloud interval, a new weather field, changed lamps,
incomplete visibility and field replacement bypass the schedule. Another
lighting update during a solve runs all stages with the new inputs.

In the same wall check, turn sunlight on and off with a dim point lamp,
then move the lamp behind the wall and return it. The RTX 4070 gave
82 → 148 → 82 → 55 → 82 both before and after reuse. The
`terrain_under_a_roof` check also places a roof between the floor and
a stationary lamp, then removes it. The reflected red level went from
65 to 0 and back to 65. Both sequences also matched on llvmpipe.

The opaque cloud test places a haze bank behind the cloud and repeats
the view with the foreground in a nested grid. Both should match the
unobstructed view of the same cloud within 0.003 scene-linear units.
The same test holds a sky ray fixed under a uniform storm and shifts the
256 m grid in eight steps. Moving a cell face through the cloud base must
change scene-linear green by less than 0.01. On the RTX 4070 the 128 m
shift changed 0.3831 to 0.4927 with uniform mixing. All nine positions
gave 0.3767 with the ordered layers.

For display comparisons set `GENOS_SCENE_DELTA=1` and compare settled
`atmosphere_upload` records. They include the camera, sky radiance,
directional light, extinction per kilometre, weather bytes, exposure and
swapchain output. A PNG taken from an HDR10 surface records the SDR
companion image. It cannot establish what the desktop compositor showed.
Compare the presentation modes as well as the pixel values.

Set `Scene::night_sky` from `NightSky::at(latitude, day, hour, phase)`
when driving the sun from a calendar. Pass degrees north, fractional
day of year, local solar hours and orbital phase in turns. Zero is new,
0.25 is first quarter and 0.5 is full. A scene without a night clock
keeps the existing sky. Atmospheric extinction must be positive.

The `night` field in `atmosphere_upload` reports the direction towards
the moon, the illuminated fraction and the rotation of the star field.
At night the diffuse scale reaches 0.35 with no moon and 3 with a full
moon overhead. These are relative to the clear-air table's night values.
The scale fades to the original table as the sun rises. Clouds obscure
the celestial image along view and reflection rays. Each outdoor receiver traces toward
the moon to attenuate only its share of diffuse sky and reflected ground
light. The moonless floor and point lamps remain independent. Once the
sun falls below twilight, the same projection cache can serve the moon.
Low angles and points outside the cache use the weather ray directly.

Every terminal cone probe traces toward the moon from its lifted origin.
The chain pass runs on all cascades, including zero, after the GPU has
compacted the active probes. It computes visibility after selecting the
probe's start and stores the float in word 21. Each bin and each of the
four terrain directions reads the same value. The weight pass can reuse
the word after tracing. Directional cone occlusion and the ground and sky
colours remain separate per ray. This shares work within a probe and adds
no cross-frame history.

For a timing comparison, use a night view over high terrain where receivers
lie outside the projected shadow band. Check `CONE_MS chain` and `trace0`
together, then compare the full `GPU_MS frame` interval. The chain now
includes the shared weather rays.

Run `cargo test --locked -p genos-render --test gate_presented cloud_shadows_only -- --nocapture`
to move a cloud across a full moon and repeat with a new moon.

Run `cargo test --locked -p genos-render --test froxel_gpu moon -- --test-threads=1 --nocapture`
to check sky visibility through weather, lunar phase and floor lighting.

### Check shader expansion on cold starts

HDR composition shares one atmospheric trace between sky and terrain,
including frames where cone lighting has already resolved the surface.
Local fog still goes in front of the sky. For terrain, apply local fog
before the distance haze. Without a directional light, regional weather
uses only optical depth and skips the lamp lookup.

Run `cargo test --locked -p genos-render --test shader_defines` with
SPIR-V Tools installed. The test inlines calls in a temporary copy of
the HDR shader and checks the expanded size. Repeated calls to
`outdoor_radiance` and `weather_path` grew that copy to 9.1 MB even
though the compiled module passed the normal size check. Sharing the
trace reduced it to 1.2 MB. The test guards against duplication.
Measure actual compilation on the target driver with a fresh pipeline
cache and check `first scene pipeline lighting compose hdr` in the
editor log. Repeat with the same cache to separate startup costs from
steady frame times.

The same test compiles `reflections_water.frag` and limits its expanded
module to 4 MB. The water surface used to trace sunlight and moonlight
at each scattering and crest call site. It also traced the sky separately
for reflection above water and transmission below. Sharing the incident
light at the surface point and selecting the one ray that can see the sky
reduced the expanded shader from 7.43 MB to 3.59 MB. Wave normals, the
directional scattering term and the path to the camera remain separate.

The first scene log reports `regional sky`, `weather shelter`,
`projected weather shadows` and `water surface` when the scene needs
those pipelines. Check the cache line for a new cache on the intended
device. The editor normally reuses `genos-debug/pipeline-cache` across
output directories. A fresh screenshot directory alone can give a warm
result. Keep the user's cache intact and mount a private empty directory
at that path for a cold comparison. The packaged game uses the cache
under its output directory.

Use the `gate_presented` water, river, foam and caustics tests to check
the waterline and submerged view. The `froxel_gpu` daylight and cloud
motion cases cover moving shadows and reflected sky. Keep the solar
filter and site traversal loops rolled in the projected shadow and
sky passes. Each filter tap evaluates the vertical particle profiles.

### Regional sky and sea sampling

With at least 64 KiB of weather columns, a directional light and enough
free space in the resident scene, Genos traces a 96 × 56 grid across
the perspective view on Low and 176 × 104 on other presets. Low traces
5,376 sky samples per refresh instead of 18,304. It retains the full
row stride and allocation so the sea and surface grids keep their
addresses. Sun projections and weather simulation use the same inputs
on every preset. Switching grid sizes invalidates the cached sky.

An unchanged view, light, sea mode, grid size, weather field
and cloud phase reuse that grid across TAA jitter. Moving the camera
or advancing the clouds refreshes it. With `GENOS_SCENE_DELTA=1`,
`weather_sky_grid samples=96x56` reports the Low grid and
`weather_sky age_frames=0` marks a refresh. Each sample stores transmission,
cloud contribution, low particle depth and weighted lighting. The
renderer interpolates transmission before applying the current sky
colour and celestial discs. If the cloud contributions of the four
samples span at least 0.22, trace the sky ray directly. A trial at
0.40 on Low left visible rectangular patches above the coastal cloud
bank. Both grids use the same threshold. Direct tracing
targets sharp cloud edges that otherwise follow the grid in visible
steps. The sea keeps its existing interpolation. The view grid excludes
other camera origins and directions outside the view. Set `GENOS_FULL_SKY=1` before the renderer opens
to trace the sky, sea, glass and distant surfaces directly for comparison.

On an RTX 4070, two High runs at Veyra's snowy ridge took 8.38 and
9.21 ms per frame at the median with the old 0.08 threshold. At 0.22
they took 6.94 and 7.11 ms. The 95th percentile fell from 12.08 and
12.24 ms to 8.21 and 8.01 ms. This fixed ground camera looks across
a shallow cloud band that previously triggered many direct rays.
Across the 1280 × 720 SDR captures the mean absolute channel change
was below 0.025 on a 0–255 scale, with a maximum of 13. These figures
measure the whole GPU frame at this camera. Other views can have
different costs.

Compared with tracing every ray on the rebuilt pack, High averaged
0.080 channel levels of error and Low averaged 0.512. The median GPU
frame took 16.55 ms with direct rays, 7.67 ms on High and 7.86 ms
on Low while other builds ran. Low still shows a softer horizon and
some small steps. The wider Low cells can trigger enough direct rays
to offset the savings of a smaller grid in this view.
Repeat from the game root with

```sh
GENOS_HDR_EXPOSURE_MODE=fixed GENOS_HDR_EV100=1 GENOS_HDR_OUTPUT=sdr \
AE_WEATHER_MANUAL=1 GENOS_GPU_TIMES=1 GENOS_LIGHTING_PRESET=high \
./editor --view veyra-snow --fixed-camera ground --weather-day 180 \
  --weather-hour 12 --aa taa --headless --frames 260 \
  --drive '{"do":"command","id":"play"}'
```

In a descending survey view, the HDR renderer can also share the integral
up to opaque geometry. The camera must be at least 1024 m above sea level
with a forward Y component below −0.25. Scopes and monitor views keep
direct rays. The 328 × 184 grid uses 965,632 bytes of spare scene space.
Without that space the renderer keeps the sky cache and traces surfaces
directly. The high bit of the sky pointer marks the extra grid.

The renderer samples current depth after rasterisation on every frame.
Samples are at least four pixels apart. Each stores transmission,
scattering, lighting and range in units of 16 m. Half precision retains sub-metre
steps at short range. A pixel within 1 km, beside a depth discontinuity
or on a sharp cloud edge traces its own ray. Interpolation requires
all four ranges within 5% and the filtered range within 0.2% of the
pixel depth. The clear sky, surface shading and gameplay queries still
use their original directions.

Run `cargo test --locked -p genos-render --test froxel_gpu descending_view_preserves -- --nocapture`
to compare a narrow wall in a bank with direct integration. The 131 × 99
view exercises partial intervals at the edge. Check the maximum red channel
difference across the wall, including the last pixels before the sky.

In daylight the sky shader adds small windblown wisps where the view
ray crosses nearby elevated cloud. Each segment contributes its visible
share up to 2 km, fading to zero at 3.8 km. The sky grid stores that
sum in the half-word the ocean grid uses for direct transmission.
Clear rays get no wisps. Dense cloud hides the detail. The pattern
fades during a climb before the camera reaches its 2,350 m projection
plane. Only the visible sky colour changes. Shadow rays, reflections,
fog and gameplay visibility still use the simulated field.

Only the cached sky and sea views widen the sampling interval in distant
clouds. The target spacing grows with distance along each ray segment
at 16 m per kilometre, capped at 1,024 m. It exceeds the usual 224 m
spacing beyond 14 km and the 80 m crown spacing beyond 5 km. The ray
still splits at every change of interpolation neighbours, takes at least
two samples per occupied piece and integrates the whole vertical span.
Direct visibility rays and solar shadows keep their prior sampling.

Run `cargo test --locked -p genos-render --test froxel_gpu distant_sky_keeps -- --nocapture`
to compare a bank centred 61.44 km away under a narrow field of view.
The test expands the grid sideways to activate the cache without
changing the columns in view. It requires the mean absolute RGB error
to stay below a tenth of the visible change from clear air to cloud.

Distant sea uses two 96 × 56 grids. The reflection grid samples 96
azimuths and 56 logarithmic radii from 128 m to 131,072 m around the
observer. It stores sky reflected by a level surface and transmission
toward the sun or moon. Angular neighbours wrap at the azimuth seam.

The camera-to-water grid normally uses the same coordinates. From
1,024 m ASL with the camera pointing down (forward Y below −0.25)
and no magnified scope, it spreads those samples across the view.
Each ray stops at mean sea level, accounting for planetary curvature
when enabled. Rays that miss the sea stop at 131,072 m so the last
visible waves can still interpolate across the horizon. This keeps the
air along the coast from spreading across large radial intervals.
The number of grid entries stays fixed. A moving camera can trace more
rays because the view grid includes the full screen.

Wave normals still determine
the Fresnel term, celestial highlights and screen-space reflection
direction at each pixel. The reflected sun and moon discs retain their
direct rays so a narrow bank can block a bright glint. A sharp bank
narrower than the grid spacing can soften in the reflection.
Large waves can shift the reflected bank relative to the glint. Water more than 4 m from mean sea level,
nearby water and submerged views keep the direct path.

The 64 × 24 grid squared off a rounded fog bank seen from 731 m
above ground. The denser grid reduces the radial step from about 35%
to 13%. Its two ray segments use 120 KiB more of the existing scene
allocation. The frustum margin includes a full azimuth and radius
step plus 4 m of wave displacement. A zoomed scope keeps all directions.
Check the cost with a moving camera because a frozen view reuses both grids.

Run the `froxel_gpu` cases `regional_sky_preserves_the_direct_view_as_the_camera_turns`
and `distant_sea_tracks_the_reflected_sun_across_a_bank` to compare
the shared and direct traces as the camera turns and changes altitude.

Glass and water sample the same sky and cloud field along the reflected
ray. Treat the path from the eye to the pane separately. The background
already contains scattered light, so the glass pass scales both its
premultiplied colour and opacity by transmission to the pane. This is
a display-space approximation. It avoids adding foreground fog twice.

Reflections in nearby glass can show clouds behind the camera.
When a visible pane's bounds reach within 128 m, the sky pass can
trace 96 × 80 directions around the eye. The samples concentrate near
the horizon. The grid uses 120 KiB of spare scene space. If the
space runs out or an authored cloud sheet is active, glass keeps direct
tracing. With `GENOS_SCENE_DELTA=1`, look for
`weather_glass_grid samples=96x80` on each refresh.

The grid approximates the reflection origin with the eye, so nearby
banks can shift relative to a direct trace from the pane. Solar and
lunar discs, sharp cloud edges and fragments at least 128 m away
keep the trace from the pane. Each fragment retains its own Fresnel
weight and transmission from the eye. The `passing_cloud` check below
also compares the reflected halo with direct rays. It hides and restores
the nearby pane under fixed weather to check the grid refresh.

Run `cargo test --locked -p genos-render --test froxel_gpu moving_bank -- --nocapture`
to check the solar reflection. A 96 m bank crosses the reflected ray
in 8 m steps. At 736 m altitude the eye and water rays are 224 m apart.
The eye keeps over 99% direct sunlight throughout. In the fixed EV 0
Lavapipe test the centre pixel's green channel went from 226 to 77
and back to 226 in 25 frames. The test checks the direction and symmetry
of the change in the presented image. Use the CPU path for physical
transmission through the cloud.

Run `cargo test --locked -p genos-render --test gate_presented passing_cloud -- --nocapture`
for a vertical pane. The bank stays behind the camera. At the centre of
the bank the ray from the eye passes underneath at 81 m while the
reflection passes through at 401 m. Hide the pane at every step to
separate the transmitted sky from the reflection. On an RTX 4070 the
green channel difference fell from 90 to 5 and recovered to 97.
With the weather grid disabled the difference stayed above 89.

Run `cargo test --locked -p genos-render --test froxel_gpu coastal_descent -- --nocapture`
for the three receivers in one moving view. The camera descends from 118 to
106 m along the reflected sun ray while the cloud moves 192 m across it.
The left half of the disk reflects from horizontal glass above a slope.
The right half reflects from the ocean. A second pass hides the glass to
measure its contribution without interrupting the first pass. The CPU
checks that sunlight at the eye stays above 99% and transmission at the
receivers falls below 1% in the middle of the crossing.

The 49 frames use fixed exposure at 129 × 129. Settle exposure from
the first frame so an adapting camera cannot bias the moving cloud.
On Lavapipe the largest Low/High difference was three green codes.
Each entry gives the lowest clear and highest shaded readings. The
glass column measures the change when the pane is hidden.

| EV | Preset | Slope | Glass difference | Ocean |
| ---: | --- | ---: | ---: | ---: |
| 0 | Low | 151 → 127 | 103 → 13 | 226 → 77 |
| 0 | High | 153 → 130 | 101 → 13 | 226 → 77 |
| 1 | Low | 115 → 93 | 139 → 18 | 209 → 55 |
| 1 | High | 118 → 95 | 137 → 18 | 209 → 55 |
| 2 | Low | 83 → 66 | 171 → 22 | 186 → 39 |
| 2 | High | 85 → 68 | 169 → 21 | 186 → 39 |

The old water check required a drop over 150 levels while the reflected
sun clipped at 255. With AgX the drop at EV 0 is 149. Keep the absolute
check at EV 1, matching the fixed game review. At all three exposures
require a clear reading over 180 and a drop over 60% of that reading.

### Air between the eye and the water

With regional weather and HDR compose, the water draw reads the
scene-linear buffer for refraction and screen-space reflections.
It traces air to the wave surface and removes the shared foreground
from the opaque seabed before attenuating the refracted light in water.
This assumes the bent ray crosses the same foreground as the eye ray.
Refraction near sharp silhouettes can violate that assumption.
The surface reflection and transmission combine before eye-path
attenuation and scattering. The intensifier, exposure and display
transform follow. The byte-only path retains a display-space blend
because it has no scene radiance buffer.

Run `cargo test --locked -p genos-render --test froxel_gpu sea_and_foreground -- --nocapture`.
A 64 m wide aerosol bank crosses only the eye ray. The test compares
the displayed RGB with the CPU AgX transform of each 8-bit linear
sample. At 90° solar azimuth the clear reflection rounded to 3 in red
at EV 0. That rounding alone could shift the AgX result by more than
four levels. Use 15° azimuth to include some forward scattering while
keeping the solar disk outside the view. At EV 0 and 1 the RTX 4070
gave green values of 25 and 12 in clear air and 100 and 50 through haze.

Run `cargo test --locked -p genos-render --test gate_presented deep_water -- --nocapture`.
The albedo control changes the uncovered seabed from red to green. With
80 m of water, both colours produced the same pixel. Removing the haze
changed the blue channel by 13 levels on an RTX 4070. The test isolates
background leakage. Compare shorelines separately in a lit scene.

Run `cargo test --locked -p genos-render --test gate_presented glass`.
Moving a dense bank from behind the test pane to in front reduced the
green channel difference between pane and background from 85 to zero.
Disabling `weather_grid` left the difference at 85 in both views.

### Sunlight on a curved horizon

Terrain cameras project distant geometry down by the horizon drop.
The original mesh and the lighting field still use the surveyed height.
When reading surface depth, `lighting_surface_offset` adds the drop back
to the eye-relative position before the shadow query. Keep the original
distance for fog and keep the original mesh for real blockers.

At 220 m the drop is about 3.8 mm. That can put the sun ray below
its own receiver even after the 3 mm surface offset and 1 mm ray start.
Run `cargo test --locked -p genos-render --test gate_presented curved_runway -- --nocapture`.
Before the correction an unobstructed panel had direct luma 167 at
150 m and zero at 240 m. The corrected panel stays at 167 at 150, 240,
400 and 1000 m on an RTX 4070. An overhead panel outside the sight line
reduces the reading to zero at every distance. With `landscape_sun`
disabled the overhead panel has no effect and the check fails.

## Measure a neutral target

Run the GPU checks in separate processes, as in `scripts/ci-gate-knockout.sh`.
Even with one test thread, lighting workers from earlier scenes continued
building fields while the next test ran. A combined run exceeded 7 GiB
on an RTX 4070. All 23 tests passed separately under a 6 GiB process
group limit. To repeat on a Linux desktop with a systemd user session,
run this from the engine root with the Vulkan driver selected.

```bash
set -euo pipefail
suite=(cargo test --locked -p genos-render --test froxel_gpu --)
names=$("${suite[@]}" --list | sed -n 's/: test$//p')
test -n "$names"
while read -r name; do
  systemd-run --user --wait -P --working-directory="$PWD" \
    -p MemoryMax=6G -p MemorySwapMax=0 --setenv=WAYLAND_DISPLAY \
    --setenv=VK_DRIVER_FILES "${suite[@]}" "$name" --exact
done <<< "$names"
```

Run `cargo test --locked -p genos-render --test froxel_gpu fog_transmission_stops -- --nocapture`.
The fixture measures the centre of a white wall in scene-linear light with
fixed exposure and zero fog albedo. Let lighting settle for 128 frames on the
first wall and 48 on subsequent walls before taking the clear reference.
The wall half-width and half-height are 40% of range up to 16 m,
with a minimum of 6% of range to keep the centre clear of the edges.
The original sweep exceeded a 5 GiB memory limit on Lavapipe. Reducing
only the 5 km target still exceeded that limit. Sizing the targets at
all ranges brought peak memory to 2 GiB in the isolated test. All 60
readings stayed within 0.00025 of the reference. With `fog_depth`
disabled, the first reading rose to 1 instead of 0.60653.

A warm start occasionally moved from 0.38477 to 0.38672 between
frames 49 and 56, enough to fail the independent drift check.
On an RTX 4070 the clear 5 m wall changed from
0.3721 to 0.3867 by frame 41. Sampling after 24 frames gave an apparent
transmission of 0.6178 instead of 0.6065. Check the clear wall again after
both far planes and reject drift of 0.5% or more. This check measures settled
transmission only.

At 0.001 per metre the software Vulkan test measured 0.99495, 0.97507,
0.90486, 0.60663, 0.36778 and 0.00674 at 5, 25, 100, 500, 1000 and
5000 m. Repeat each sample three times and double the far plane. Require
both absolute error and total spread below 0.01. The finite bank control
starts at 100 m and ends at 200 m. A wall at 99 m must stay clear.

// The cone-traced cascades on the GPU (experimental, lighting key
// `cone_cascades`). Included into gpu.rs, as lighting_gpu.rs is: the passes
// use the lighting descriptor set, its layout and its push constant. The
// field (`cone_field.rs`) is built on a thread when the world or its glTF
// model changes or the eye leaves its clip volumes, uploaded over a few
// frames, and then every frame the passes in `shaders/cone_*.comp` run before
// compose, the light pass (`cone_light.comp`) first.

/// Words a coarse voxel holds on the GPU (`cone_common.glsl` CONE_VOXEL): the
/// six ways' and the lamps' light and area, occupancy, seat, albedo, each
/// way's surface along its axis, each way's sun share (kept by the light
/// pass; 0 here), and each way's front along its axis.
const CONE_COARSE_VOXEL_WORDS: usize = 26;
/// Bytes of the field uploaded each frame.
const CONE_UPLOAD_STEP: usize = 64 << 20;
/// The first interval's reach in cascade-0 probe spacings.
const CONE_T0: f32 = 2.5;
/// Push flags: the merge and the shade weigh each probe by what passes to it.
const CONE_SEE_MERGE: u32 = 1;
const CONE_SEE_SHADE: u32 = 2;
/// Push flag, knockout only: seat probes on their pixels' mean
/// ([`crate::gate::CONE_FIELD_SEAT`]).
const CONE_PIXEL_SEAT: u32 = 4;
/// Push flag: a metal's specular light is on (`cone_specular.glsl`
/// CONE_SPECULAR_FLAG; key `cone_cascades.specular`).
const CONE_SPECULAR_FLAG: u32 = 256;
/// Push flag: point-lamp direct light is on (`cone_cascades.direct_lamps`).
const CONE_DIRECT_LAMPS_FLAG: u32 = 512;
/// Push flag: sun direct light and sun bounce are on (`cone_cascades.sun`).
const CONE_SUN_FLAG: u32 = 1024;
/// Push flag: indirect cascade GI bounce is on (`cone_cascades.bounce`).
const CONE_BOUNCE_FLAG: u32 = 2048;
/// Push flag: `cone_passing` sight test in `cone_light.comp` (`cone_cascades.sight_test`).
const CONE_SIGHT_LIGHT_FLAG: u32 = 4096;
/// Push flag: sky light is on (`lighting.sky`).
const CONE_SKY_FLAG: u32 = 8192;
/// Push flag: world-layer probes are on (`cone_cascades.world_layer`).
const CONE_WORLD_LAYER_FLAG: u32 = 16_384;
/// Push flag: clip-swap and walk stability guard (`crate::gate::CONE_CLIP_STABLE`).
const CONE_CLIP_STABLE_FLAG: u32 = 32_768;
/// Header word of the specular list's offset (`cone_specular.glsl`
/// CONE_SPECULAR_LAYOUT), and of its count, cleared each frame
/// (CONE_SPECULAR_COUNT).
const CONE_SPECULAR_LAYOUT_AT: u64 = 104;
const CONE_SPECULAR_COUNT_AT: u64 = 53;
/// Knockout only: the share of the screen's probes the tables are sized for
/// ([`crate::gate::CONE_TABLE_CAP`]).
const CONE_KNOCKOUT_SHARE: u64 = 16;
/// Work-buffer layout, as `cone_common.glsl` has it.
const CONE_HEADER_WORDS: u64 = 1536;
// Eight groups of 32 occluders, four bounds per group, 256 bins per bound.
// Shared between halves and regenerated during insert, before any cone traces.
const CONE_TABLE_START: u64 = CONE_HEADER_WORDS + 8 * 4 * 256;
// Two words per cached cone in each half, at most 40 MiB across five levels.
const CONE_VISIBILITY_CAP: u64 = 1 << 19;
const CONE_REUSE_VISIBILITY: u32 = 1 << 16;
/// Keep a corner probe and the lamp light it carries on the same side of the wall.
const CONE_CORNER_BOUNCE_FLAG: u32 = 1 << 17;
/// A lamp at grazing incidence still has to clear the crossing wall.
const CONE_GRAZING_LAMP_FLAG: u32 = 1 << 18;
const CONE_FOLD_SHADOW_FLAG: u32 = 1 << 19;
const CONE_CONTACT_SHADOW_FLAG: u32 = 1 << 20;
const CONE_WORLD_LAMP_DETAIL_FLAG: u32 = 1 << 21;
const CONE_LAMP_EDGE_FLAG: u32 = 1 << 22;
const CONE_LAMP_CORNER_FLAG: u32 = 1 << 23;
const CONE_LAMP_OUTLINE_FLAG: u32 = 1 << 24;
const CONE_LANDSCAPE_FLAG: u32 = 1 << 25;
const CONE_LANDSCAPE_PLANE_FLAG: u32 = 1 << 26;
/// Active moving-solid AABBs in the work-buffer header (`cone_common.glsl`
/// CONE_MOVER_COUNT / CONE_MOVER_DATA): count word, then up to
/// [`CONE_MAX_MOVERS`] records of 12 f32 words (curr_min, curr_max, prev_min,
/// prev_max). Used by `cone_sun` for moving-object sun shadows and by
/// `cone_map_list.comp` to re-trace still-lamp tiles crossed by movers.
const CONE_MOVER_COUNT_AT: u64 = 576;
const CONE_MOVER_DATA_AT: u64 = 580;
const CONE_MAX_MOVERS: usize = 64;
/// World-space padding around a mover's AABB for still-lamp tile invalidation.
const CONE_MOVER_MAP_PAD: f32 = 0.04;
/// The pixel pick's record in the header (`cone_common.glsl` CONE_PICK).
const CONE_PICK_AT: u64 = 256;
const CONE_PICK_HEAD: usize = 16;
const CONE_PICK_LEVEL: usize = 104;
/// The own probe's first cones at each level (`cone_gather.glsl`), two words
/// a cone, after the pick's levels.
const CONE_PICK_DIRS_AT: usize = 480;
const CONE_PICK_DIRS: usize = 8;
/// The own probe's next-cascade probes at each level, four words each.
const CONE_PICK_UP_AT: usize = 512;
const CONE_PICK_PROBE: usize = 12;
/// Push flag bits of the debug view (`cone_common.glsl` CONE_VIEW_SHIFT).
const CONE_VIEW_SHIFT: u32 = 4;
const CONE_HASH_WORDS: u64 = 10;
const CONE_PROBE_WORDS: u64 = 32;
const CONE_CONE_WORDS: u64 = 4;
/// Cascade 0's probes for each `probe_px` square of the screen. The voxel
/// layer with each pixel's eight neighbours measured 2.8 in the hall (floors
/// seen at a grazing angle add to it), so 6 leaves room; gate B fails if it
/// does not.
const CONE_PROBE_SLACK: u64 = 6;
/// Each cascade holds this share of the probes of the one below (measured
/// 1/3.1 with the neighbours spread: probes on a surface, at twice the spacing).
const CONE_CASCADE_SHARE: u64 = 3;
const CONE_MIN_CAP: u64 = 64;
/// Cascade-0 room for the world layer's probes (`cone_world.comp`): one a
/// surface face in overlapping 1, 2, 4 and 8 m levels out to 128 m.
const CONE_WORLD_CAP: u64 = 16_384;
/// Header words cleared each frame; the layout follows them.
const CONE_CLEARED: u64 = 64;
const CONE_LAYOUT_AT: u64 = 64;
const CONE_PIPES: usize = 22;
const CONE_TRACE: usize = 3;
const CONE_TRACE_NO_OCCLUDERS: usize = 20;
const CONE_PIPE_NAMES: [&str; CONE_PIPES] = [
    "cone-insert",
    "cone-compact",
    "cone-chain",
    "cone-trace",
    "cone-weights",
    "cone-merge",
    "cone-shade",
    "cone-lamp-starts",
    "cone-spread",
    "cone-light",
    "cone-world",
    "cone-sun",
    "cone-resolve",
    "cone-fill",
    "cone-targets",
    "cone-lamp",
    "cone-map-list",
    "cone-map-trace",
    "cone-specular",
    "cone-startup-direct",
    "cone-trace-no-occluders",
    "cone-landscape",
];
/// GPU timestamps a frame's cone passes write: one before the first pass and
/// one after each stage in [`CONE_STAGE_NAMES`].
const CONE_STAGES: usize = 19;
const CONE_STAMPS: u32 = 20;
/// The stages `cone_pass_ms` times, in frame order. `trace0`..`trace4` are
/// the cascades' traces; `lamp_rays` is each cascade-0 probe's rays at its
/// lamp targets; `shade` gathers the probes' light at one pixel of
/// each square, `resolve` spreads it to every pixel, `fill` gathers for the
/// pixels with no match; `sun` is the shadow-edge pixels' own sun rays;
/// `specular` is the metal pixels' specular cones.
pub(crate) const CONE_STAGE_NAMES: [&str; CONE_STAGES] =
    ["light", "lamps", "insert", "world", "compact", "chain", "trace0", "trace1", "trace2", "trace3", "trace4", "weights", "merge", "lamp_rays", "shade", "resolve", "fill", "sun", "specular"];
/// Header words of last frame's tables (`cone_common.glsl` CONE_PREV_LAYOUT).
const CONE_PREV_LAYOUT_AT: u64 = 112;
/// Header words of the merged cones' offsets, one a cascade
/// (`cone_common.glsl` CONE_MERGED_LAYOUT): the other half's cone tables.
const CONE_MERGED_LAYOUT_AT: u64 = 137;
/// The most frames a probe keeps its cones before it traces them again. The
/// period is the bounce's history over the frame's time, so the cones lag
/// the bounce by about what it already lags: four frames when three fit in
/// the history, three when two do, and two otherwise.
const CONE_KEEP_FRAMES: u32 = 4;
/// Lamp maps (`cone_common.glsl`, Lamp maps): the header's counters (cleared
/// each frame) and head words, the most lamps mapped, a lamp's words (its
/// head, 5456 tiles of 5 words, 349,184 cells of 2 words), a lamp's tiles,
/// the tile list's room, and a tile's cells.
const CONE_MAP_COUNT_AT: u64 = 160;
const CONE_MAP_COUNTERS: u64 = 16;
const CONE_MAP_HEAD_AT: u64 = 176;
const CONE_MAP_LAMPS: u64 = 64;
const CONE_MAP_TILES: u64 = 5456;
const CONE_MAP_LAMP_WORDS: u64 = 8 + CONE_MAP_TILES * 5 + 698_368;
const CONE_MAP_LIST: u64 = 8192;
const CONE_MAP_LEVELS: usize = 5;
/// Header words of the gather grid's and the fill list's offsets
/// (`cone_common.glsl` CONE_GATHER_LAYOUT).
const CONE_GATHER_LAYOUT_AT: u64 = 96;
/// Header words of last frame's eye and whether its probes are in the work
/// buffer (`cone_common.glsl` CONE_PREV_EYE), for the light pass.
const CONE_PREV_EYE_AT: u64 = 92;
/// Frame-time window (seconds) used to pick the steady-state cone keep period
/// ([`CONE_KEEP_FRAMES`]). Voxels themselves update immediately (`toward = 1.0`)
/// with no exponential history lag.
const CONE_KEEP_WINDOW: f32 = 0.1;
/// Frames after any light or sky change during which kept cones are bypassed
/// (`period = 1`) and all world-layer probes refresh each frame so multi-bounce
/// light settles in a few frames instead of waiting on cached cones or
/// one-in-eight world turns.
const CONE_LIGHT_FLUSH_FRAMES: u32 = 4;
/// Threads the light pass runs a fine brick and a coarse brick.
const CONE_BRICK_VOXELS: u64 = 512;
const CONE_APRON_VOXELS: u64 = 488;
const CONE_IND_PROBES_AT: u64 = 188;
const CONE_IND_CONES_AT: u64 = 203;
const CONE_IND_MAP_TRACE_AT: u64 = 218;
const CONE_IND_FILL_AT: u64 = 221;
const CONE_IND_SUN_AT: u64 = 224;
const CONE_IND_SPECULAR_AT: u64 = 227;
const CONE_SUN_INDEX_AT: u64 = 230;
const CONE_PREV_PLANES_AT: u64 = 231;
const CONE_PREV_CLIP_AT: u64 = 1352;
// End of the shared header, after the previous clip volumes.
const MOVING_OCCLUDERS_AT: u64 = CONE_PREV_CLIP_AT + 12;
const MOVING_OCCLUDERS_MAX: usize = 12;
const _: () = assert!(MOVING_OCCLUDERS_AT + 1 + 13 * MOVING_OCCLUDERS_MAX as u64 <= CONE_HEADER_WORDS);

fn pack_moving_occluders(shapes: &[crate::MovingOccluder], words: &mut Vec<u32>) {
    words.clear();
    words.push(0);
    if !crate::gate::guard(crate::gate::CONE_MOVING_OCCLUDERS) {
        return;
    }
    for proxy in shapes.iter().take(MOVING_OCCLUDERS_MAX) {
        let m = &proxy.pose;
        for vector in [&m[12..15], &m[0..3], &m[4..7], &proxy.half[..]] {
            words.extend(vector.iter().map(|f| f.to_bits()));
        }
        words.push(u32::from(proxy.cylinder));
        words[0] += 1;
    }
}
/// Lamps a probe's target list holds (`cone_common.glsl` CONE_TARGETS), and
/// the header words of the lists' offsets, one a cascade.
const CONE_TARGETS: u64 = 16;
const CONE_TARGET_LAYOUT_AT: u64 = 98;
/// Words a gathered pixel holds: its light, and the lamps it carries
/// (`cone_common.glsl` CONE_GATHER_WORDS). The grid rounds each screen axis up separately.
const CONE_GATHER_WORDS: u64 = 5;
/// Directional starts in cone_lamp_starts.comp. Larger scenes fall back
/// to the original root for lamps beyond this table.
const CONE_INDEXED_LAMPS: u32 = 2048;
const CONE_START_WORDS: u64 = CONE_INDEXED_LAMPS as u64 * 8;
/// Unpacked irradiance and four shares for the exact gather pixel.
const CONE_REUSE_WORDS: u64 = 7;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
struct ConeScreen {
    dims: [u32; 2],
    scale: u32,
}

impl ConeScreen {
    fn new([width, height, ..]: [u32; 4], scale: u32) -> Self {
        Self { dims: [width, height], scale: scale.clamp(1, 4) }
    }

    fn pixels(self) -> u64 {
        u64::from(self.dims[0]) * u64::from(self.dims[1])
    }

    fn cells(self) -> u64 {
        let [x, y] = self.dims.map(|n| n.div_ceil(self.scale));
        u64::from(x) * u64::from(y)
    }
}

fn cone_dirs(theta: u32, c: u32) -> u64 {
    let t = u64::from(theta) << c;
    2 * t * t
}
/// Cascade sizes and word offsets in the work buffer, from the voxel layer's
/// cap: so many probes for the screen, each hash at most half full.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct ConeLayout {
    hash: [u64; 5],
    cap: [u64; 5],
    hash_at: [u64; 5],
    probes_at: [u64; 5],
    cones_at: [u64; 5],
    dirs: [u64; 5],
    visibility: [u32; 5],
    count: u32,
    /// The sun list (`cone_sun.comp`): a word a screen pixel.
    sun_at: u64,
    /// One record per gather cell and one fill-list slot per screen pixel.
    gather_at: u64,
    fill_at: u64,
    /// The specular list (`cone_specular.comp`): a word a screen pixel.
    specular_at: u64,
    /// Each cascade's lamp target lists ([`CONE_TARGETS`] words a probe).
    targets_at: [u64; 5],
    /// What cascade 0's probes' rays saw of their targets.
    seen_at: u64,
    half_words: u64,
    words: u64,
}

/// `world` is cascade 0's room for the world layer's probes
/// ([`CONE_WORLD_CAP`]; none under the table-cap knockout).
fn cone_layout(theta: u32, count: u32, pixels: u64, probe_px: u32, screen: ConeScreen, ranked: bool, world: u64) -> ConeLayout {
    let px = u64::from(probe_px.max(1));
    let base = pixels.div_ceil(px * px).max(1) * CONE_PROBE_SLACK;
    let count = count.min(5);
    let mut l = ConeLayout { count, ..ConeLayout::default() };
    let mut at = CONE_TABLE_START;
    // Budget at most one cached cone per gather cell in each cascade.
    // Cones outside this prefix still trace exact visibility.
    let visibility_cap = screen.cells().min(CONE_VISIBILITY_CAP);
    let mut cap = base + world;
    for c in 0..count as usize {
        let k = u32::try_from(c).unwrap_or(0);
        l.cap[c] = cap.max(CONE_MIN_CAP);
        l.hash[c] = (2 * l.cap[c]).next_power_of_two();
        l.dirs[c] = cone_dirs(theta, k);
        l.hash_at[c] = at;
        at += l.hash[c] * CONE_HASH_WORDS;
        l.probes_at[c] = at;
        at += l.cap[c] * CONE_PROBE_WORDS;
        l.cones_at[c] = at;
        let cones = l.cap[c] * l.dirs[c];
        at += cones * CONE_CONE_WORDS;
        l.visibility[c] = u32::try_from(cones.min(visibility_cap)).unwrap_or(0);
        at += 2 * u64::from(l.visibility[c]);
        cap = cap.div_ceil(CONE_CASCADE_SHARE);
    }
    for c in 0..count as usize {
        l.targets_at[c] = at;
        at += l.cap[c] * CONE_TARGETS;
    }
    l.seen_at = at;
    at += l.cap[0] * CONE_TARGETS;
    // Only the cascades and their lamp data survive into the next frame.
    // The shade and resolve passes rebuild all screen lists after the
    // previous compute reads have completed. Share them across both halves.
    l.half_words = at - CONE_TABLE_START;
    at += l.half_words;
    l.sun_at = at;
    at += screen.pixels();
    at += CONE_START_WORDS;
    l.gather_at = at;
    at += screen.cells() * CONE_GATHER_WORDS;
    if ranked && screen.scale > 1 {
        at += screen.cells() * CONE_REUSE_WORDS;
    }
    l.fill_at = at;
    at += screen.pixels();
    l.specular_at = at;
    at += screen.pixels();
    l.words = at;
    l
}

impl ConeLayout {
    /// The same layout `by` words further on: the other of the work buffer's
    /// two halves.
    fn shifted(&self, by: u64) -> Self {
        let mut l = *self;
        for at in l.hash_at.iter_mut().chain(&mut l.probes_at).chain(&mut l.cones_at).chain(&mut l.targets_at) {
            *at += by;
        }
        l.seen_at += by;
        l
    }

    /// Last frame's tables as the shaders read them (`cone_common.glsl`
    /// CONE_PREV_LAYOUT): for each cascade its hash size, hash, cap, cones
    /// and target lists.
    fn prev_header(&self) -> Vec<u32> {
        let w = |v: u64| u32::try_from(v).unwrap_or(u32::MAX);
        (0..5).flat_map(|c| [w(self.hash[c]), w(self.hash_at[c]), w(self.cap[c]), w(self.cones_at[c]), w(self.targets_at[c])]).collect()
    }

    /// The header words the shaders read it from (`cone_common.glsl`).
    fn header(&self) -> Vec<u32> {
        let w = |v: u64| u32::try_from(v).unwrap_or(u32::MAX);
        (0..5)
            .flat_map(|c| [w(self.hash[c]), w(self.cap[c]), w(self.hash_at[c]), w(self.probes_at[c]), w(self.cones_at[c])])
            // The light grid replaced the per-frame voxel lamp hash. Keep
            // its disabled header slots so the sun and gather offsets stay put.
            .chain([0, 0, w(self.sun_at)])
            .collect()
    }
}

/// Dispatch sizes travel with their field, including during a clip swap.
#[derive(Default)]
struct ConeFieldDispatch {
    surfaces: u32,
    distant: DistantLandscape,
    light_voxels: u64,
    coarse_bricks: u64,
}

/// The renderer's cone-cascade state.
struct ConeGpu {
    pipes: [Handle; CONE_PIPES],
    occluders: Vec<crate::pack::GpuOcc>,
    occluders_changed: bool,
    table: Buffer,
    fine: Buffer,
    records: Buffer,
    coarse: Buffer,
    work: Buffer,
    /// The world, model, lamps and lamp radius the field was built for.
    key: u64,
    building: Option<(u64, [f32; 3], std::thread::JoinHandle<ConeBuilt>)>,
    /// The eye the resident field's clip volumes are about.
    clip_eye: [f32; 3],
    ground_key: u64,
    ground_meshes: crate::cone_field::GroundMeshes,
    landscape: Buffer,
    landscape_capacity: u64,
    retire_regions: bool,
    /// The resident field has its fine levels (not the coarse levels alone).
    has_fine: bool,
    /// Buffer index, bytes, cursor and destination offset. Index 4 is the region cache.
    pending: Vec<(usize, Vec<u8>, usize, u64)>,
    /// Fill the replacement while the resident field remains bound.
    next: Vec<Buffer>,
    retired: [Vec<Buffer>; 2],
    next_full: bool,
    next_pairs: u32,
    budget: LandscapeBudget,
    preparation: LandscapePreparation,
    prepared: Option<(u64, u32)>,
    prepared_points: Option<(u64, u32)>,
    next_report: String,
    dispatch: ConeFieldDispatch,
    next_dispatch: ConeFieldDispatch,
    /// This frame's eye, and last frame's when its probes are still in the
    /// work buffer (the light pass reads their irradiance).
    eye: [f32; 3],
    prev_eye: Option<[f32; 3]>,
    volume_push: Option<[u32; 12]>,
    /// When the light pass last ran (its blend steps by real frame time), and
    /// whether the field in use is new (its voxels take their light at once).
    lit_at: Option<std::time::Instant>,
    fresh: bool,
    visibility_pairs: u32,
    /// Frames recorded: which share of the world layer is traced this frame.
    frames: u32,
    ready: bool,
    /// Which half of the work buffer this frame's cascades are in (the other
    /// holds last frame's, whose cones a probe keeps until its turn), and
    /// the layout the last recorded frame used.
    half: u64,
    last_layout: ConeLayout,
    /// The work buffer's shape (theta, cascades, screen, probe_px, ranked grid, mapped lamps).
    work_shape: (u32, u32, ConeScreen, u32, bool, u64),
    /// The lamp maps' word offset in the work buffer, the lamps mapped, and
    /// whether the maps are still to be cleared (a new buffer).
    maps_at: u64,
    maps_lamps: u64,
    maps_new: bool,
    /// The field's number: up one with each new field.
    map_field: u32,
    map_started: Option<std::time::Instant>,
    /// Knockout only ([`crate::gate::CONE_LAMP_FOLLOW`]): the lamps were
    /// written once and are kept.
    lamps_frozen: bool,
    /// Lights in the scene, suns included: the lamp pass's lamp count.
    scene_lights: u32,
    /// Active top-level `ViewMode` (after compose-guard overrides).
    debug_view_mode: crate::ViewMode,
    layout: ConeLayout,
    /// The last build's sizes, for the debug tools.
    report: String,
    /// Each solid's pose last frame, and the solids that moved within
    /// [`CONE_MOVER_SECONDS`]: the field leaves them out.
    solid_poses: Vec<[f32; 5]>,
    solid_bounds: Vec<([f32; 3], [f32; 3])>,
    mover_words: Vec<u32>,
    moving_occluders: Vec<u32>,
    mover_count: u32,
    movers: std::collections::BTreeMap<usize, std::time::Instant>,
    /// The solids left out of the field in use, and of the one building.
    field_movers: std::collections::BTreeSet<usize>,
    building_movers: std::collections::BTreeSet<usize>,
    /// The eye's velocity (metres a second, smoothed), when it was last
    /// read, and how long the last field took from the start of its build
    /// until it was resident: a walker's next field is built about where the
    /// eye will be when it arrives.
    eye_velocity: [f32; 3],
    eye_seen: Option<([f32; 3], std::time::Instant)>,
    build_started: Option<std::time::Instant>,
    build_seconds: f32,
    /// The pixel the shade records what it reads for ([`Gpu::cone_pick`]).
    pick: Option<[u32; 2]>,
    /// The suns' directions the faces' sun shares were marched for, and the
    /// frames of the re-march still to run after they changed.
    sun_key: u64,
    sun_turns: u32,
    /// Hash of all lights, sky, and cone light-contribution toggles from the
    /// previous frame, plus remaining flush frames (`period = 1`, full world
    /// layer) and whether last frame ran a full world-layer pass.
    light_key: u64,
    light_key_set: bool,
    sun_step: light_key::SunStep,
    resident_relight: ResidentRelight,
    point_key: u64,
    traced_point_key: Option<u64>,
    landscape_points: Option<u64>,
    light_flush: u32,
    prev_world_full: bool,
    /// The passes' timestamp pool ([`CONE_STAMPS`] a flight), and the flight
    /// the last recorded frame stamped.
    time_pool: Handle,
    time_flight: Option<usize>,
    // The field can become ready while the other flight is still running.
    profile_ready: [Option<bool>; 2],
    /// Current and previous frame view-projection frustum planes (6 normalized
    /// planes as `f32::to_bits`), previous/resident/next clip boxes (3 fine
    /// clip levels × 4 i32 words as u32 bits), scene sun index, and geometry
    /// key for lamp maps.
    view_proj: [f32; 16],
    prev_planes: [u32; 24],
    field_clip: [u32; 12],
    next_clip: [u32; 12],
    prev_clip: [u32; 12],
    sun_index: u32,
    map_scene_key: (u64, u64, u64),
    voxel_inputs: u64,
    last_voxel_inputs: u64,
}

impl ConeGpu {
    fn has_probe_data(&self) -> bool {
        self.prev_eye.is_some() && !self.work.buffer.is_null()
    }

    fn new() -> Self {
        Self {
            pipes: [std::ptr::null_mut(); CONE_PIPES],
            occluders: Vec::new(),
            occluders_changed: false,
            table: Buffer::empty(),
            fine: Buffer::empty(),
            records: Buffer::empty(),
            coarse: Buffer::empty(),
            work: Buffer::empty(),
            key: 0,
            building: None,
            clip_eye: [0.0; 3],
            ground_key: 0,
            ground_meshes: crate::cone_field::GroundMeshes::default(),
            landscape: Buffer::empty(),
            landscape_capacity: 0,
            retire_regions: false,
            has_fine: false,
            pending: Vec::new(),
            next: Vec::new(),
            retired: Default::default(),
            next_full: false,
            next_pairs: 0,
            budget: LandscapeBudget::default(),
            preparation: LandscapePreparation::default(),
            prepared: None,
            prepared_points: None,
            next_report: String::new(),
            dispatch: ConeFieldDispatch::default(),
            next_dispatch: ConeFieldDispatch::default(),
            eye: [0.0; 3],
            prev_eye: None,
            volume_push: None,
            lit_at: None,
            fresh: true,
            visibility_pairs: 0,
            frames: 0,
            ready: false,
            half: 0,
            last_layout: ConeLayout::default(),
            work_shape: Default::default(),
            maps_at: 0,
            maps_lamps: 0,
            maps_new: false,
            map_field: 1,
            map_started: None,
            lamps_frozen: false,
            scene_lights: 0,
            debug_view_mode: crate::ViewMode::Full,
            layout: ConeLayout::default(),
            report: String::new(),
            solid_poses: Vec::new(),
            solid_bounds: Vec::new(),
            mover_words: Vec::new(),
            moving_occluders: vec![0],
            mover_count: 0,
            movers: std::collections::BTreeMap::new(),
            field_movers: std::collections::BTreeSet::new(),
            building_movers: std::collections::BTreeSet::new(),
            eye_velocity: [0.0; 3],
            eye_seen: None,
            build_started: None,
            build_seconds: CONE_BUILD_SECONDS,
            pick: None,
            sun_key: 0,
            sun_turns: 0,
            light_key: 0,
            light_key_set: false,
            sun_step: Default::default(),
            resident_relight: ResidentRelight::default(),
            point_key: 0,
            traced_point_key: None,
            landscape_points: None,
            light_flush: 0,
            prev_world_full: false,
            time_pool: std::ptr::null_mut(),
            time_flight: None,
            profile_ready: [None; 2],
            view_proj: [0.0; 16],
            prev_planes: [0; 24],
            field_clip: [0; 12],
            next_clip: [0; 12],
            prev_clip: [0; 12],
            sun_index: u32::MAX,
            map_scene_key: (0, 0, 0),
            voxel_inputs: 0,
            last_voxel_inputs: 0,
        }
    }
}

fn cone_frustum_planes(m: &[f32; 16]) -> [u32; 24] {
    let row = |r: usize| [m[r], m[4 + r], m[8 + r], m[12 + r]];
    let add = |a: [f32; 4], b: [f32; 4]| [a[0] + b[0], a[1] + b[1], a[2] + b[2], a[3] + b[3]];
    let sub = |a: [f32; 4], b: [f32; 4]| [a[0] - b[0], a[1] - b[1], a[2] - b[2], a[3] - b[3]];
    let r0 = row(0);
    let r1 = row(1);
    let r2 = row(2);
    let r3 = row(3);
    let raw = [add(r3, r0), sub(r3, r0), add(r3, r1), sub(r3, r1), r2, sub(r3, r2)];
    let mut out = [0u32; 24];
    for (i, p) in raw.iter().enumerate() {
        let len = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
        let inv = if len > 1.0e-8 { 1.0 / len } else { 0.0 };
        out[i * 4] = (p[0] * inv).to_bits();
        out[i * 4 + 1] = (p[1] * inv).to_bits();
        out[i * 4 + 2] = (p[2] * inv).to_bits();
        out[i * 4 + 3] = (p[3] * inv).to_bits();
    }
    out
}

/// What a cone-cascade field depends on: the world and its glTF model. The
/// light grid updates each frame, so a lamp that moves or
/// changes does not rebuild it.
fn cone_world_key(world: &World) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    world.identity().hash(&mut h);
    world.gltf_surface.as_ref().map(|g| g.key()).hash(&mut h);
    h.finish()
}

/// The share of the faces whose sun share the light pass marches again each
/// frame after a sun turned (`cone_light.comp` CONE_SUN_SHARE): the re-march
/// runs over this many frames.
const CONE_SUN_SHARE: u32 = 8;

#[path = "cone_gpu/light_key.rs"]
mod light_key;
use light_key::{cone_light_key, cone_sun_key};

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
    bytes[3].extend([0; 8]);
    dispatch.surfaces = ground.append_visibility(&mut bytes[3]);
    if dispatch.surfaces != 0 {
        let base = landscape_address((directory + 8) as u64);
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

include!("cone_gpu/landscape.rs");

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

/// A field's build and upload time before one has been measured (seconds).
const CONE_BUILD_SECONDS: f32 = 1.5;
/// The furthest ahead of the eye a field is centred (metres): kept within the
/// finest clip volume's inner core (4 m half-width minus 1 m fade = 3 m) and
/// equal to [`crate::cone_field::CLIP_MOVE`] so stopping never strands the eye
/// outside its own fine clip volume or triggers a snap-back rebuild.
const CONE_LEAD_MOST: f32 = 2.0;
/// A field is in use from when it arrives until the next does, a build's
/// time later: its middle is where the eye is halfway through that.
const CONE_LEAD_BUILDS: f32 = 1.5;
/// Treat a one-frame move across the whole fine clip as a teleport.
/// Shorter steps are common on fast flights and slow frames.
const CONE_JUMP: f32 = 8.0;
/// The share of a frame's measured velocity taken into the smoothed one a
/// tenth of a second (by frame time).
const CONE_VELOCITY_SECONDS: f32 = 0.1;

/// Where the eye will be in the middle of the time a field whose build
/// starts now is in use: the eye moved on by its velocity over
/// [`CONE_LEAD_BUILDS`] of the last build's time, at most [`CONE_LEAD_MOST`]
/// an axis. A walker outran the field: built about where
/// the eye was, it arrived 1.4 s later with the eye metres past its middle,
/// near surfaces read coarser probes until the next one, and the light on
/// them changed with each field (Anthony's walk, 26 Nov 2026).
fn cone_eye_ahead(eye: [f32; 3], velocity: [f32; 3], seconds: f32) -> [f32; 3] {
    std::array::from_fn(|a| eye[a] + (velocity[a] * seconds * CONE_LEAD_BUILDS).clamp(-CONE_LEAD_MOST, CONE_LEAD_MOST))
}

/// Packed first-hit pairs per surface in cone_landscape.glsl.
const LANDSCAPE_PAIRS: u32 = 64;

fn cone_line(n: u64) -> (u32, u32) {
    let groups = n.div_ceil(64);
    let x = groups.min(65_535);
    (u32::try_from(x).unwrap_or(1), u32::try_from(groups.div_ceil(x.max(1))).unwrap_or(1))
}

/// The pixel that gathers for the square of `scale` pixels holding `pixel`:
/// the square's middle (`cone_common.glsl` `cone_gather_pixel`).
fn cone_gather_pixel(pixel: [u32; 2], scale: u32, dims: [u32; 2]) -> [u32; 2] {
    std::array::from_fn(|a| ((pixel[a] / scale) * scale + scale / 2).min(dims[a].saturating_sub(1)))
}

/// Whether the eye has moved far enough from the clip volumes' centre that
/// they are built again around it.
fn cone_clip_stale(built: [f32; 3], eye: [f32; 3]) -> bool {
    (0..3).any(|a| (built[a] - eye[a]).abs() > crate::cone_field::CLIP_MOVE)
}

/// Cone mode runs only the cascades: the old pipeline's direct pass, shadows,
/// GI, ambient fill, denoiser and compose reuse are off, and compose takes the
/// cascades' light as the surface's emitted light. The settings the user wrote stay as they are.
fn cone_effective(settings: &mut genos_scene::LightingSettings) {
    if !settings.cone.enabled {
        return;
    }
    settings.direct.enabled = false;
    settings.restir_di = false;
    settings.gi.enabled = false;
    settings.world_cache.enabled = false;
    settings.bounce.count = 0;
    settings.ambient.mode = genos_scene::AmbientMode::Off;
    settings.emissive = true;
    // Nothing carries over between frames in this mode: the denoiser's
    // history and compose reuse would hold an old frame's light.
    settings.denoiser.enabled = false;
    settings.compose_reuse = false;
}

/// World-space AABB of `solid` at its current scene transform.
fn cone_solid_aabb(
    scene: &genos_scene::Scene,
    index: usize,
    solid: &genos_scene::Solid,
) -> ([f32; 3], [f32; 3]) {
    let place = scene.solid_point(
        index,
        genos_scene::Vec3::new(
            solid.position.x,
            solid.position.y + solid.height * 0.5,
            solid.position.z,
        ),
    );
    let yaw = scene.solid_yaw(index);
    let half = solid.size * 0.5;
    let reach = match solid.shape {
        genos_scene::Shape::Circle => half,
        genos_scene::Shape::Square => half * (yaw.cos().abs() + yaw.sin().abs()),
    };
    let hy = solid.height * 0.5;
    (
        [place.x - reach, place.y - hy, place.z - reach],
        [place.x + reach, place.y + hy, place.z + reach],
    )
}

impl Gpu {
    /// Build, upload and size the cone field for this world when cone mode is on.
    /// Note which solids moved since last frame; the solids that moved
    /// within [`CONE_MOVER_SECONDS`]. Also builds the compact GPU mover AABB
    /// table (`mover_words`) for sun shadows and still-lamp tile invalidation.
    fn note_cone_movers(&mut self, scene: &genos_scene::Scene) -> std::collections::BTreeSet<usize> {
        let now = std::time::Instant::now();
        let poses: Vec<[f32; 5]> = scene
            .solids()
            .enumerate()
            .map(|(i, s)| {
                let p = scene.solid_point(i, s.position);
                [p.x, p.y, p.z, scene.solid_yaw(i), s.size + s.height]
            })
            .collect();
        let bounds: Vec<([f32; 3], [f32; 3])> = scene
            .solids()
            .enumerate()
            .map(|(i, s)| cone_solid_aabb(scene, i, s))
            .collect();
        let mut moved_now = std::collections::BTreeSet::new();
        if poses.len() == self.cone.solid_poses.len() {
            for (i, (a, b)) in poses.iter().zip(&self.cone.solid_poses).enumerate() {
                if a != b {
                    self.cone.movers.insert(i, now);
                    moved_now.insert(i);
                }
            }
        } else {
            self.cone.movers.clear();
            self.cone.solid_bounds.clear();
        }
        let prev_bounds = std::mem::replace(&mut self.cone.solid_bounds, bounds);
        self.cone.solid_poses = poses;
        self.cone.movers.retain(|_, at| now.duration_since(*at).as_secs_f32() < CONE_MOVER_SECONDS);
        let active: std::collections::BTreeSet<usize> = self.cone.movers.keys().copied().collect();
        self.cone.mover_words.clear();
        let mut count = 0u32;
        for &i in active.union(&self.cone.field_movers) {
            if count as usize >= CONE_MAX_MOVERS {
                break;
            }
            let Some(&(curr_min, curr_max)) = self.cone.solid_bounds.get(i) else {
                continue;
            };
            let (prev_min, prev_max) = if moved_now.contains(&i) {
                prev_bounds.get(i).copied().unwrap_or((curr_min, curr_max))
            } else {
                // Sentinel (prev_min.x > prev_max.x): omitted from field for sun
                // shadows, but did not move this frame so still-lamp tiles stay valid.
                ([1.0, 0.0, 0.0], [-1.0, 0.0, 0.0])
            };
            let pad = CONE_MOVER_MAP_PAD;
            let cmin = [curr_min[0] - pad, curr_min[1] - pad, curr_min[2] - pad];
            let cmax = [curr_max[0] + pad, curr_max[1] + pad, curr_max[2] + pad];
            let pmin = if prev_min[0] <= prev_max[0] {
                [prev_min[0] - pad, prev_min[1] - pad, prev_min[2] - pad]
            } else {
                prev_min
            };
            let pmax = if prev_min[0] <= prev_max[0] {
                [prev_max[0] + pad, prev_max[1] + pad, prev_max[2] + pad]
            } else {
                prev_max
            };
            for v in [cmin, cmax, pmin, pmax] {
                for c in v {
                    self.cone.mover_words.push(c.to_bits());
                }
            }
            count += 1;
        }
        self.cone.mover_count = count;
        active
    }

    fn sync_cone(&mut self, world: &World, eye: [f32; 3]) -> Result<(), String> {
        self.retire_cone_slot(self.flight);
        let cone = self.lighting.settings.cone;
        if !cone.enabled {
            return Ok(());
        }
        self.cone_swap_next();
        self.cone.eye = eye;
        pack_moving_occluders(&world.moving_occluders, &mut self.cone.moving_occluders);
        let key = cone_world_key(world);
        // One build at a time: each holds a field, and a thread a frame once
        // ran the machine out of memory in a minute.
        // The fine levels are clip volumes about the eye: a new world, or an
        // eye that has left the middle of the volumes, builds them again
        // (the field in use stays until the new one is resident).
        // A new world first gets its coarse levels alone, which build in a
        // fraction of the time, so cone mode lights at once; the fine levels
        // follow in the next build.
        let new_world = self.cone.key != key;
        // A moving solid is left out of the field: the field is built on a
        // thread now and then, and held a mover where it stood then, so the
        // pixels on the mover started their cones inside its old copy and
        // went black (Anthony, 25 Nov 2026: the moving green box). A solid
        // that starts to move builds the field again without it.
        let movers = self.note_cone_movers(&world.scene);
        let mover_held = !movers.is_subset(&self.cone.field_movers);
        // The eye's velocity, by frame time; a jump of the camera is not one.
        let now = std::time::Instant::now();
        if let Some((last, at)) = self.cone.eye_seen {
            let dt = now.duration_since(at).as_secs_f32();
            let step: [f32; 3] = std::array::from_fn(|a| eye[a] - last[a]);
            if dt > 0.0 {
                let jumped = step.iter().any(|s| s.abs() > CONE_JUMP);
                let share = 1.0 - (-dt / CONE_VELOCITY_SECONDS).exp();
                for a in 0..3 {
                    let measured = if jumped { 0.0 } else { step[a] / dt };
                    self.cone.eye_velocity[a] += (measured - self.cone.eye_velocity[a]) * if jumped { 1.0 } else { share };
                }
            }
        }
        self.cone.eye_seen = Some((eye, now));
        // The field is built about where the eye will be when it arrives,
        // and built again when that place leaves the middle of the volumes.
        let ahead = cone_eye_ahead(eye, self.cone.eye_velocity, self.cone.build_seconds);
        let stale = new_world || mover_held || !self.cone.has_fine || cone_clip_stale(self.cone.clip_eye, ahead);
        let approach = landscape_ahead(eye, self.cone.eye_velocity, self.cone.build_seconds);
        let eye = ahead;
        let budget = (u64::from(cone.landscape_cache_mib) << 20).min(u64::from(self.max_storage_range) & !0xfffff);
        let field = &self.cone.dispatch.distant;
        // Let the first visibility pass finish so the fine build can reuse its regions.
        let tracing = self.cone.ready && cone.bounce && !new_world && !field.regions.is_empty()
            && self.cone.visibility_pairs < LANDSCAPE_PAIRS;
        if !tracing && self.cone.building.is_none() && self.cone.next.is_empty() && self.cone.pending.is_empty()
            && (stale || budget != field.budget || self.cone.ground_key != crate::cone_field::ground_key(world, self.cone.clip_eye, &field.candidates))
        {
            self.cone.build_started = Some(now);
            let scene = cone_without_solids(&world.scene, &movers);
            self.cone.building_movers = movers;
            let gltf = world.gltf_surface.clone();
            let fine = !new_world;
            let resident = (self.cone.ready && !new_world && !mover_held && self.cone.visibility_pairs == LANDSCAPE_PAIRS)
                .then_some(field);
            let hold = field.nearest(approach).filter(|_| !new_world && field.budget == budget);
            let distant = DistantLandscape::capture(world, approach, budget, resident);
            let anchors: Vec<_> = distant.regions.iter().filter(|r| !r.reused).map(|r| r.anchor).collect();
            let input = crate::cone_field::GroundSnapshot::capture_cached(world, eye, &anchors, &mut self.cone.ground_meshes);
            self.cone.ground_key = crate::cone_field::ground_key(world, eye, &distant.candidates);
            let handle = std::thread::Builder::new()
                .name("cone-field".into())
                .spawn(move || {
                    let ground = input.resolve(eye, false);
                    cone_build(&scene, gltf.as_deref(), eye, fine, &ground).with_distant(distant, &input, hold)
                })
                .map_err(|e| format!("cone field thread: {e}"))?;
            self.cone.building = Some((key, eye, handle));
        }
        if self.cone.building.as_ref().is_some_and(|(_, _, h)| h.is_finished()) {
            if let Some((k, at, handle)) = self.cone.building.take() {
                let built = handle.join().map_err(|_| "cone field thread panicked".to_string())?;
                if k == key {
                    let fine = built.fine;
                    self.cone_take_field(k, built)?;
                    self.cone.clip_eye = at;
                    self.cone.has_fine = fine;
                    self.cone.field_movers = std::mem::take(&mut self.cone.building_movers);
                }
            }
        }
        let (screen, spacing) = self.cone_grid();
        let pixels = screen.pixels();
        self.cone.scene_lights = u32::try_from(world.scene.light_len()).unwrap_or(u32::MAX);
        self.cone.sun_index = (0..world.scene.light_len())
            .find(|&i| {
                let d = world.scene.light(i).direction;
                d.x * d.x + d.y * d.y + d.z * d.z > 1.0e-8
            })
            .and_then(|i| u32::try_from(i).ok())
            .unwrap_or(u32::MAX);
        let sun_key = if cone.sun { cone_sun_key(&world.scene) } else { 0 };
        if sun_key != self.cone.sun_key {
            self.cone.sun_key = sun_key;
            self.cone.sun_turns = CONE_SUN_SHARE;
        }
        self.cone.point_key = light_key::point_positions(world);
        let light_key = cone_light_key(world, &self.lighting.settings, &mut self.cone.sun_step);
        if !self.cone.light_key_set {
            self.cone.light_key = light_key;
            self.cone.light_key_set = true;
        } else if light_key != self.cone.light_key {
            self.cone.light_key = light_key;
            self.cone.light_flush = CONE_LIGHT_FLUSH_FRAMES;
        }
        // A map for each of the scene's lights (a sun's is never asked for).
        let mapped = if cone.lamp_map_tiles == 0 { 0 } else { (world.scene.light_len() as u64).max(16).next_power_of_two().min(CONE_MAP_LAMPS) };
        let ranked = u64::from(self.cone.scene_lights) > CONE_TARGETS;
        let shape = (cone.theta, cone.count, screen, spacing, ranked, mapped);
        if pixels > 0 && (self.cone.work_shape != shape || self.cone.work.buffer.is_null()) {
            // Knockout only: tables for a share of the screen and no room for
            // the world layer (its room alone held a small scene's probes,
            // and the knocked-out gate stayed green).
            let guarded = crate::gate::guard(crate::gate::CONE_TABLE_CAP);
            let sized = if guarded { pixels } else { pixels / CONE_KNOCKOUT_SHARE };
            let layout = cone_layout(cone.theta, cone.count, sized, spacing, screen, ranked, if guarded { CONE_WORLD_CAP } else { 0 });
            let maps_at = layout.words;
            let words = maps_at + CONE_MAP_LIST + mapped * CONE_MAP_LAMP_WORDS;
            self.idle_device();
            let mut old = std::mem::replace(&mut self.cone.work, Buffer::empty());
            self.destroy_buffer(&mut old);
            let share = self.light_families();
            // Indirect dispatch and storage, transfer destination for clears,
            // transfer source for cone stats and pixel inspection.
            self.cone.work = self.make_buffer_queues(words * 4, 0x100 | 0x20 | 0x2 | 0x1, Memory::Device, &share)?;
            self.cone.work_shape = shape;
            self.cone.maps_at = maps_at;
            self.cone.maps_lamps = mapped;
            self.cone.maps_new = true;
            self.cone.layout = layout;
            self.cone.prev_eye = None;
            if self.lighting.ready {
                self.write_lighting_sets()?;
            }
        }
        if self.cone.time_pool.is_null() && self.timestamp_period > 0.0 {
            self.cone.time_pool = self.make_query_pool_n(2 * CONE_STAMPS)?;
        }
        if self.cone.pipes[0].is_null() && self.lighting.ready {
            let codes: [&[u8]; CONE_PIPES] = [CONE_INSERT_SPV, CONE_COMPACT_SPV, CONE_CHAIN_SPV, CONE_TRACE_SPV, CONE_WEIGHTS_SPV, CONE_MERGE_SPV, CONE_SHADE_SPV, CONE_LAMP_STARTS_SPV, CONE_SPREAD_SPV, CONE_LIGHT_SPV, CONE_WORLD_SPV, CONE_SUN_SPV, CONE_RESOLVE_SPV, CONE_FILL_SPV, CONE_TARGETS_SPV, CONE_LAMP_SPV, CONE_MAP_LIST_SPV, CONE_MAP_TRACE_SPV, CONE_SPECULAR_SPV, CONE_STARTUP_DIRECT_SPV, CONE_TRACE_SPV, CONE_LANDSCAPE_SPV];
            let mut batch = compute_batch::Batch::new(self);
            for (index, ((target, name), code)) in self.cone.pipes.iter_mut().zip(CONE_PIPE_NAMES).zip(codes).enumerate() {
                // Disable CONE_TRACE_OCCLUDERS in the second trace pipeline.
                let spec = (index == CONE_TRACE_NO_OCCLUDERS).then_some((0, 0));
                batch.add(target, name, code, spec);
            }
            block(|| batch.compile(&mut self.pipeline_times))?;
        }
        Ok(())
    }

    /// A built field: new buffers, and its bytes queued for upload.
    fn cone_take_field(&mut self, key: u64, built: ConeBuilt) -> Result<(), String> {
        let ConeBuilt { bytes, report, dispatch, clip, uploads, .. } = built;
        // An empty clip in open air has no probes or surfaces to move.
        // Keep the live descriptors and history if the directory also matches.
        if self.cone.ready && self.cone.has_fine && built.fine && self.cone.key == key
            && self.cone.visibility_pairs == LANDSCAPE_PAIRS
            && self.cone.dispatch.same_empty_field(&dispatch)
        {
            self.cone.dispatch.distant = dispatch.distant;
            self.cone.report = report;
            self.finish_cone_build();
            return Ok(());
        }
        self.prepare_landscape(&dispatch.distant)?;
        self.cone.pending = uploads.into_iter().map(|(at,b)| (4,b,0,at)).collect();
        let share = self.light_families();
        if self.cone.ready && self.cone.next.is_empty() {
            // A field is resident and lighting: fill the new one beside it.
            for b in &bytes {
                let size = u64::try_from(b.len().max(16)).unwrap_or(16);
                let made = self.make_buffer_queues(size, 0x20 | 0x2 | 0x1, Memory::Device, &share)?;
                self.cone.next.push(made);
            }
            self.cone.pending.extend(bytes.into_iter().enumerate().map(|(k, b)| (k, b, 0, 0)));
            self.cone.next_full = false;
            self.cone.next_report = report;
            self.cone.next_pairs = 0;
            self.cone.preparation = LandscapePreparation::default();
            self.cone.next_dispatch = dispatch;
            self.cone.next_clip = clip;
            self.cone.key = key;
            return Ok(());
        }
        self.idle_device();
        for (k, b) in bytes.iter().enumerate() {
            let target = match k {
                0 => &mut self.cone.table,
                1 => &mut self.cone.fine,
                2 => &mut self.cone.records,
                _ => &mut self.cone.coarse,
            };
            let mut old = std::mem::replace(target, Buffer::empty());
            self.destroy_buffer(&mut old);
            let size = u64::try_from(b.len().max(16)).unwrap_or(16);
            let made = self.make_buffer_queues(size, 0x20 | 0x2 | 0x1, Memory::Device, &share)?;
            match k {
                0 => self.cone.table = made,
                1 => self.cone.fine = made,
                2 => self.cone.records = made,
                _ => self.cone.coarse = made,
            }
        }
        self.cone.pending.extend(bytes.into_iter().enumerate().map(|(k, b)| (k, b, 0, 0)));
        self.cone.report = report;
        self.cone.visibility_pairs = 0;
        self.cone.dispatch = dispatch;
        self.cone.field_clip = clip;
        self.cone.prev_clip = clip;
        self.cone.fresh = true;
        self.cone.ready = false;
        self.cone.lamps_frozen = false;
        self.cone.key = key;
        if self.lighting.ready {
            self.write_lighting_sets()?;
        }
        Ok(())
    }

    /// Record the next part of the field's upload into this frame.
    fn cone_upload(&mut self) -> Result<(), String> {
        if self.cone.pending.is_empty() {
            return Ok(());
        }
        self.retire_landscape()?;
        let mut budget = CONE_UPLOAD_STEP;
        let cmd = self.cmd;
        let mut pending = std::mem::take(&mut self.cone.pending);
        for (k, bytes, cursor, offset) in &mut pending {
            if budget == 0 {
                break;
            }
            let end = (*cursor + budget).min(bytes.len());
            if end > *cursor {
                let dst = match (self.cone.next.get(*k), *k) {
                    (Some(next), _) => next.buffer,
                    (None, 0) => self.cone.table.buffer,
                    (None, 1) => self.cone.fine.buffer,
                    (None, 2) => self.cone.records.buffer,
                    (None, 4) => self.cone.landscape.buffer,
                    (None, _) => self.cone.coarse.buffer,
                };
                self.write_device(cmd, dst, *offset + u64::try_from(*cursor).unwrap_or(0), &bytes[*cursor..end])?;
                budget -= end - *cursor;
                *cursor = end;
            }
        }
        pending.retain(|(_, bytes, cursor, _)| *cursor < bytes.len());
        self.cone.pending = pending;
        if self.cone.pending.is_empty() {
            let field = &self.cone.next_dispatch.distant;
            self.memory_barrier(0x1000, 0x800, 0x1000, 0x20 | 0x40);
            if self.cone.next.is_empty() {
                self.cone.ready = true;
            } else {
                let cached = self.cone.next_dispatch.surfaces == 0 && field.regions.iter().all(|r| r.reused);
                if cached && !field.regions.is_empty() { self.cone.next_pairs = LANDSCAPE_PAIRS; }
                self.cone.next_full = cached
                    || !self.lighting.settings.cone.bounce
                    || !crate::gate::guard(crate::gate::LANDSCAPE_READY);
            }
            if self.cone.next.is_empty() || self.cone.next_full {
                self.finish_cone_build();
            }
        }
        Ok(())
    }

    // Predict the next clip center from the entire wait, including visibility.
    fn finish_cone_build(&mut self) {
        if let Some(started) = self.cone.build_started.take() {
            self.cone.build_seconds = started.elapsed().as_secs_f32().clamp(0.1, 5.0);
        }
    }

    /// Put a filled next field in the resident one's place, before a frame
    /// is recorded (the lighting sets are written again).
    fn cone_swap_next(&mut self) {
        if !self.cone.next_full {
            return;
        }
        // The other flight still owns its descriptor set and can finish
        // reading the old field while we record against the new one.
        self.wait_lighting_world();
        let mut next = std::mem::take(&mut self.cone.next);
        for (k, made) in next.drain(..).enumerate() {
            let target = match k {
                0 => &mut self.cone.table,
                1 => &mut self.cone.fine,
                2 => &mut self.cone.records,
                _ => &mut self.cone.coarse,
            };
            self.cone.retired[1 - self.flight].push(std::mem::replace(target, made));
        }
        self.cone.next_full = false;
        self.cone.report = std::mem::take(&mut self.cone.next_report);
        self.cone.visibility_pairs = self.cone.next_pairs;
        self.cone.prepared = self.cone.preparation.inputs;
        self.cone.prepared_points = self.cone.preparation.points;
        self.cone.dispatch = std::mem::take(&mut self.cone.next_dispatch);
        self.cone.field_clip = self.cone.next_clip;
        self.cone.fresh = true;
        self.cone.lamps_frozen = false;
        if self.lighting.ready {
            self.write_field_sets(self.flight..self.flight + 1, false);
            self.write_field_sets(2..3, false);
        }
    }

    fn bind_cone_field(&self, set: Handle) {
        unsafe {
            (self.fns.cmd_bind_set)(self.cmd, 1, self.lighting.layout, 0, 1, &set, 0, std::ptr::null());
        }
    }

    fn cone_dispatch(&self, pipe: usize, push: [u32; 12], groups: (u32, u32)) {
        unsafe {
            (self.fns.cmd_bind_pipe)(self.cmd, 1, self.cone.pipes[pipe]);
            (self.fns.cmd_push)(self.cmd, self.lighting.layout, 0x20, 0, LIGHTING_PC_BYTES, push.as_ptr().cast::<c_void>());
            (self.fns.cmd_dispatch)(self.cmd, groups.0.max(1), groups.1.max(1), 1);
        }
    }

    fn cone_dispatch_indirect(&self, pipe: usize, push: [u32; 12], word_offset: u64) {
        unsafe {
            (self.fns.cmd_bind_pipe)(self.cmd, 1, self.cone.pipes[pipe]);
            (self.fns.cmd_push)(self.cmd, self.lighting.layout, 0x20, 0, LIGHTING_PC_BYTES, push.as_ptr().cast::<c_void>());
            (self.fns.cmd_dispatch_indirect)(self.cmd, self.cone.work.buffer, word_offset * 4);
        }
        // The same storage buffer holds the following cascades' indirect arguments.
        self.memory_barrier(0x800, 0x800 | 0x2, 0x40, 0x20 | 0x40 | 0x1);
    }

    /// Write cone timestamp `index` of this frame (0 resets the frame's set).
    fn cone_stamp(&self, index: u32) {
        self.diagnostics.cone(self.cmd, index);
        if self.cone.time_pool.is_null() {
            return;
        }
        let first = u32::try_from(self.flight).unwrap_or(0) * CONE_STAMPS;
        unsafe {
            if index == 0 {
                (self.fns.cmd_reset_query)(self.cmd, self.cone.time_pool, first, CONE_STAMPS);
            }
            // After every earlier command has finished (the bottom of the pipe).
            (self.fns.cmd_write_timestamp)(self.cmd, 0x2000, self.cone.time_pool, first + index);
        }
    }

    /// Milliseconds each stage of the last recorded frame's cone passes took
    /// on the GPU, by [`CONE_STAGE_NAMES`]. Waits for that frame. Empty when
    /// cone mode has not run or the device has no timestamps.
    pub(crate) fn cone_pass_ms(&mut self) -> Vec<(&'static str, f64)> {
        let Some(flight) = self.cone.time_flight else {
            return Vec::new();
        };
        if self.cone.time_pool.is_null() {
            return Vec::new();
        }
        self.idle_device();
        self.read_cone_times(flight, self.cone.ready)
    }

    // Called only after this slot's normal fence. No WAIT_BIT or device drain.
    fn collect_cone_profile(&mut self, slot: usize) {
        use std::fmt::Write;
        let Some(ready) = self.cone.profile_ready[slot].take() else { return };
        let times = self.read_cone_times(slot, ready);
        if times.is_empty() {
            return;
        }
        if let Some(log) = &mut self.profile {
            let _ = write!(log, "CONE_MS collected_at={} slot={slot}", self.presented);
            for (name, ms) in times {
                let _ = write!(log, " {name}={ms:.4}");
            }
            log.push('\n');
        }
    }

    fn read_cone_times(&self, flight: usize, ready: bool) -> Vec<(&'static str, f64)> {
        let mut raw = [0u64; CONE_STAGES + 1];
        let (names, stamps): (&[&str], u32) = if ready {
            (&CONE_STAGE_NAMES, CONE_STAMPS)
        } else {
            (&["startup_direct"], 2)
        };
        let got = unsafe {
            (self.fns.get_query_results)(
                self.device,
                self.cone.time_pool,
                u32::try_from(flight).unwrap_or(0) * CONE_STAMPS,
                stamps,
                std::mem::size_of_val(&raw),
                raw.as_mut_ptr().cast::<c_void>(),
                8,
                0x1,
            )
        };
        if got != 0 {
            return Vec::new();
        }
        names
            .iter()
            .enumerate()
            .map(|(k, name)| {
                // A stage is well under the 4 s of ticks a u32 holds.
                let ticks = u32::try_from(tick_delta(raw[k], raw[k + 1], self.timestamp_bits)).unwrap_or(u32::MAX);
                (*name, f64::from(ticks) * f64::from(self.timestamp_period) * 1.0e-6)
            })
            .collect()
    }

    fn mark_cone_profile(&mut self, ready: bool) {
        if self.profile.is_some() && !self.cone.time_pool.is_null() {
            self.cone.profile_ready[self.flight] = Some(ready);
        }
    }

    /// The cascades for this frame, before compose: probes, chains, cones,
    /// merge and shade. Until the first upload finishes, trace direct light
    /// from the scene without reading the field or the probe buffers.
    fn record_cone(&mut self) {
        let cone = self.lighting.settings.cone;
        let (screen, spacing) = self.cone_grid();
        let (theta, count, allocated, probe_px, ..) = self.cone.work_shape;
        if !cone.enabled || self.cone.pipes[0].is_null() || self.cone.work.buffer.is_null()
            || (theta, count, allocated, probe_px) != (cone.theta, cone.count, screen, spacing)
        {
            self.cone.prev_eye = None;
            self.cone.time_flight = None;
            return;
        }
        self.cone.time_flight = Some(self.flight);
        self.cone_stamp(0);
        let (w, h) = (self.lighting.dims[0], self.lighting.dims[1]);
        let seat = if crate::gate::guard(crate::gate::CONE_FIELD_SEAT) { 0 } else { CONE_PIXEL_SEAT };
        let sight = if cone.sight_test && crate::gate::guard(crate::gate::CONE_FACE_SIGHT) {
            CONE_SEE_MERGE | CONE_SEE_SHADE | CONE_SIGHT_LIGHT_FLAG
        } else {
            0
        };
        let flags = sight | seat | self.lighting.view_quality.cone_flags(self.lighting.settings.shadows.enabled);
        let radius = cone.lamp_radius.to_bits();
        let finest = cone.finest_probe_level();
        let view = match cone.view {
            genos_scene::ConeView::Light => match self.cone.debug_view_mode {
                crate::ViewMode::Direct | crate::ViewMode::Light => 4,
                crate::ViewMode::Bounce => 5,
                crate::ViewMode::Voxels => 7,
                crate::ViewMode::Full
                | crate::ViewMode::Albedo
                | crate::ViewMode::Normal
                | crate::ViewMode::Depth
                | crate::ViewMode::Variance
                | crate::ViewMode::Path => 0,
            },
            genos_scene::ConeView::Coverage => 1,
            genos_scene::ConeView::Dark => 2,
            genos_scene::ConeView::Specular => 3,
            genos_scene::ConeView::Direct => 4,
            genos_scene::ConeView::Bounce => 5,
            genos_scene::ConeView::CascadeLevel => 6,
            genos_scene::ConeView::VoxelField => 7,
            genos_scene::ConeView::LampMap => 8,
            genos_scene::ConeView::SightFail => 9,
        };
        // Knockout only ([`crate::gate::CONE_SPECULAR`]): no specular light,
        // as before a metal had any.
        let specular = cone.specular
            && crate::gate::guard(crate::gate::CONE_SPECULAR)
            && matches!(view, 0 | 3);
        let flags = flags
            | if self.cone.dispatch.surfaces > 0 || !self.cone.dispatch.distant.regions.is_empty() { CONE_LANDSCAPE_FLAG } else { 0 }
            | if crate::gate::guard(crate::gate::LANDSCAPE_PLANE) { CONE_LANDSCAPE_PLANE_FLAG } else { 0 }
            | (view << CONE_VIEW_SHIFT)
            | if specular { CONE_SPECULAR_FLAG } else { 0 }
            | if cone.direct_lamps { CONE_DIRECT_LAMPS_FLAG } else { 0 }
            | if cone.sun { CONE_SUN_FLAG } else { 0 }
            | if cone.bounce { CONE_BOUNCE_FLAG } else { 0 }
            | if self.lighting.settings.sky { CONE_SKY_FLAG } else { 0 }
            | if cone.world_layer { CONE_WORLD_LAYER_FLAG } else { 0 }
            | if crate::gate::guard(crate::gate::CONE_CORNER_BOUNCE) { CONE_CORNER_BOUNCE_FLAG } else { 0 }
            | if crate::gate::guard(crate::gate::CONE_GRAZING_LAMP) { CONE_GRAZING_LAMP_FLAG } else { 0 }
            | if crate::gate::guard(crate::gate::CONE_CONTACT_SHADOW) { CONE_CONTACT_SHADOW_FLAG } else { 0 }
            | if crate::gate::guard(crate::gate::CONE_LAMP_OUTLINE) { CONE_LAMP_OUTLINE_FLAG } else { 0 }
            | if crate::gate::guard(crate::gate::CONE_LAMP_CORNER) { CONE_LAMP_CORNER_FLAG } else { 0 }
            | if crate::gate::guard(crate::gate::CONE_LAMP_EDGE) { CONE_LAMP_EDGE_FLAG } else { 0 }
            | if crate::gate::guard(crate::gate::CONE_WORLD_LAMP_DETAIL) { CONE_WORLD_LAMP_DETAIL_FLAG } else { 0 }
            | if crate::gate::guard(crate::gate::CONE_FOLD_SHADOW) { CONE_FOLD_SHADOW_FLAG } else { 0 }
            | if crate::gate::guard(crate::gate::CONE_CLIP_STABLE) { CONE_CLIP_STABLE_FLAG } else { 0 };
        // Trace and specular use lamp.z for the ground reflectance instead
        // of the lamp radius. White restores sky from every direction.
        let ground = if crate::gate::guard(crate::TERRAIN_SKY) {
            let [r, g, b] = self.lighting.settings.ambient.ground.map(crate::gltf_draw::quantize_u8);
            u32::from_le_bytes([r, g, b, 255])
        } else {
            u32::MAX
        };
        let push = |c: u32| [w, h, finest, 0, c, theta, count, spacing, flags, CONE_T0.to_bits(), radius, 0];
        if !self.cone.ready {
            self.cone.prev_eye = None;
            if matches!(view, 0 | 4) && crate::gate::guard(crate::gate::CONE_FIRST_FRAME) {
                self.diagnostics.pass(self.cmd, "startup_direct");
                self.cone_dispatch(19, push(0), (w.div_ceil(8), h.div_ceil(8)));
                self.memory_barrier(0x800, 0x800, 0x40, 0x20 | 0x40);
                self.cone_stamp(1);
                self.mark_cone_profile(false);
            } else {
                self.cone.time_flight = None;
            }
            return;
        }
        self.cone.volume_push = Some(push(0));
        // Knockout only: the lamps written once and kept, as when the field held them.
        let write_lamps = crate::gate::guard(crate::gate::CONE_LAMP_FOLLOW) || !self.cone.lamps_frozen;
        // This frame's half of the work buffer, and last frame's.
        let base = self.cone.layout;
        let layout = base.shifted(self.cone.half * base.half_words);
        let before = base.shifted((1 - self.cone.half) * base.half_words);
        self.cone.half = 1 - self.cone.half;
        self.cone.last_layout = layout;
        let header = layout.header();
        let prev_header = before.prev_header();
        // The light pass first: it lights the field's voxels from this
        // frame's lamps and last frame's probes, which are still in the work
        // buffer, keyed from last frame's eye.
        self.memory_barrier(0x800, 0x1000, 0x20 | 0x40, 0x1000);
        let prev = self.cone.prev_eye.map_or([0u32; 4], |e| [e[0].to_bits(), e[1].to_bits(), e[2].to_bits(), 1]);
        let sun_idx = [self.cone.sun_index];
        let mover_count = [self.cone.mover_count];
        unsafe {
            (self.fns.cmd_update_buffer)(self.cmd, self.cone.work.buffer, CONE_PREV_EYE_AT * 4, 16, prev.as_ptr().cast::<c_void>());
            (self.fns.cmd_update_buffer)(self.cmd, self.cone.work.buffer, CONE_SUN_INDEX_AT * 4, 4, sun_idx.as_ptr().cast::<c_void>());
            (self.fns.cmd_update_buffer)(self.cmd, self.cone.work.buffer, CONE_PREV_PLANES_AT * 4, 96, self.cone.prev_planes.as_ptr().cast::<c_void>());
            (self.fns.cmd_update_buffer)(self.cmd, self.cone.work.buffer, CONE_PREV_CLIP_AT * 4, 48, self.cone.prev_clip.as_ptr().cast::<c_void>());
            (self.fns.cmd_update_buffer)(self.cmd, self.cone.work.buffer, CONE_MOVER_COUNT_AT * 4, 4, mover_count.as_ptr().cast::<c_void>());
            (self.fns.cmd_update_buffer)(
                self.cmd, self.cone.work.buffer, MOVING_OCCLUDERS_AT * 4,
                (self.cone.moving_occluders.len() * 4) as u64,
                self.cone.moving_occluders.as_ptr().cast::<c_void>(),
            );
            if !self.cone.mover_words.is_empty() {
                (self.fns.cmd_update_buffer)(
                    self.cmd,
                    self.cone.work.buffer,
                    CONE_MOVER_DATA_AT * 4,
                    (self.cone.mover_words.len() * 4) as u64,
                    self.cone.mover_words.as_ptr().cast::<c_void>(),
                );
            }
        }
        self.memory_barrier(0x1000, 0x800, 0x1000, 0x20 | 0x40);
        let ConeFieldDispatch { light_voxels, coarse_bricks, surfaces, .. } = self.cone.dispatch;
        let now = std::time::Instant::now();
        // The lamp maps' head: where they are, the time, the frame's and
        // the scene geometry's numbers, the frame's budget of tiles.
        let maps_at = self.cone.maps_at;
        let maps_lamps = self.cone.maps_lamps;
        let map_scene_key = (self.cone.key, self.mesh_field_key, self.lighting.trace_key);
        // Cone traces use voxels and analytic occluders. The landscape
        // triangle trees are tested separately at gather and resolve.
        let trace_changed = self.cone.last_voxel_inputs != self.cone.voxel_inputs
            || self.cone.map_scene_key.0 != self.cone.key
            || self.cone.map_scene_key.2 != self.lighting.trace_key
            || self.cone.occluders_changed;
        self.cone.last_voxel_inputs = self.cone.voxel_inputs;
        let geometry_changed = self.cone.map_scene_key != map_scene_key || self.cone.occluders_changed;
        self.cone.occluders_changed = false;
        if self.cone.map_scene_key != map_scene_key {
            self.cone.map_scene_key = map_scene_key;
            self.cone.map_field = self.cone.map_field.wrapping_add(1).max(1);
        }
        let map_ms = now.duration_since(*self.cone.map_started.get_or_insert(now)).as_millis();
        let map_tiles = cone.lamp_map_tiles;
        let map_head = [
            u32::try_from(maps_at + CONE_MAP_LIST).unwrap_or(0),
            u32::try_from(maps_lamps).unwrap_or(0),
            u32::try_from(map_ms & 0x7fff_ffff).unwrap_or(0),
            self.cone.frames.wrapping_add(1).max(1),
            self.cone.map_field,
            map_tiles,
            u32::try_from(maps_at).unwrap_or(0),
            u32::try_from(CONE_MAP_LIST).unwrap_or(0),
            cone.lamp_radius.to_bits(),
            cone.moving_rays,
            cone.moving_near.to_bits(),
        ];
        let dt = self.cone.lit_at.map_or(1.0, |t| now.duration_since(t).as_secs_f32().min(1.0));
        let fresh = self.cone.fresh;
        let flushing = self.cone.light_flush > 0;
        let prev_world_full = self.cone.prev_world_full;
        // A probe traces its cones one frame in `period` and keeps them the
        // others (cone_trace.comp): every frame while a field is new, while
        // lights/sky are flushing, or when no last frame is in the buffer.
        let same_geometry = !fresh && prev[3] == 1 && !trace_changed;
        let period: u32 = if !same_geometry || flushing {
            1
        } else if dt * 3.0 <= CONE_KEEP_WINDOW {
            CONE_KEEP_FRAMES
        } else if dt * 2.0 <= CONE_KEEP_WINDOW {
            3
        } else {
            2
        };
        let toward: f32 = 1.0;
        self.cone.lit_at = Some(now);
        self.cone.fresh = false;
        let mut light_push = push(0);
        if !crate::gate::guard(crate::gate::CONE_WORLD_FADE) {
            light_push[3] = 2;
        }
        light_push[11] = toward.to_bits();
        // The frame's count for the sun shares' turns; bit 31 marches every
        // face (a new field), bit 30 this frame's share of them (a sun
        // turned within the last CONE_SUN_SHARE frames), bit 29 marks that
        // last frame ran a full world-layer pass so no face holds stale light.
        let turning = self.cone.sun_turns > 0;
        self.cone.sun_turns = if fresh { 0 } else { self.cone.sun_turns.saturating_sub(1) };
        light_push[4] = (self.cone.frames & 0x1fff_ffff)
            | if fresh { 0x8000_0000 } else { 0 }
            | if turning { 0x4000_0000 } else { 0 }
            | if prev_world_full { 0x2000_0000 } else { 0 };
        let inputs = (self.cone.light_key, self.cone.map_field);
        let relight = self.cone.light_flush == CONE_LIGHT_FLUSH_FRAMES || (fresh && flushing);
        let prepared = self.cone.prepared.take() == Some(inputs) && !geometry_changed;
        if !self.cone.next.is_empty() && self.cone.pending.is_empty() && !self.cone.next_full {
            self.cone.next_full = !cone.bounce || self.prepare_next_light(push(0), ground, inputs, geometry_changed);
            if self.cone.next_full {
                self.finish_cone_build();
            }
        }
        if !cone.bounce {
            self.cone.visibility_pairs = 0;
        }
        let start = self.cone.visibility_pairs;
        // A replacement may have finished tracing the point lamps before
        // the sun changed. Validate both its new and retained regions.
        let prepared_points = self.cone.prepared_points.take();
        let points = Some(self.cone.point_key);
        if fresh {
            let traced = prepared_points == Some((self.cone.point_key, self.cone.map_field));
            let retained = self.cone.dispatch.distant.regions.iter().any(|region| region.reused);
            if traced && (!retained || self.cone.landscape_points == points) {
                self.cone.landscape_points = points;
            } else {
                self.cone.landscape_points = None;
            }
        }
        if geometry_changed || !cone.bounce || start < LANDSCAPE_PAIRS {
            self.cone.landscape_points = None;
        }
        let reuse_points = self.cone.landscape_points == points;
        let stages = self.cone.resident_relight.passes(
            relight,
            self.cone.sun_step.small,
            reuse_points && !fresh,
        );
        let relight = !stages.is_empty();
        // A visibility batch adds links, never direct irradiance. The seven
        // exchanges and both filters leave the direct surface slot intact.
        let stages = if relight {
            stages
        } else if !fresh && !geometry_changed && (1..LANDSCAPE_PAIRS).contains(&start) {
            &LANDSCAPE_STAGES[1..]
        } else {
            &LANDSCAPE_STAGES[..]
        };
        if cone.bounce && start == LANDSCAPE_PAIRS && relight {
            self.cone.landscape_points = points;
        }
        let distant = &self.cone.dispatch.distant;
        for (level, samples) in (0..).zip(std::iter::once(surfaces).chain(distant.regions.iter().map(|r| r.samples))) {
            if samples == 0 || !cone.bounce || (prepared && !relight) || !(fresh || start < LANDSCAPE_PAIRS || relight) {
                continue;
            }
            // Reused regions still hold their filtered irradiance. Moving the
            // local clip alone does not change their light or visibility.
            if level != 0 && start == LANDSCAPE_PAIRS && !relight && !geometry_changed
                && distant.regions[usize::try_from(level - 1).unwrap_or(0)].reused
            {
                continue;
            }
            let mut pass = push(0);
            pass[5] = level;
            // Only the initial field has no predecessor to light the scene.
            if start < LANDSCAPE_PAIRS {
                self.cone.visibility_pairs = self.trace_landscape(pass, samples, start, 4);
                self.memory_barrier(0x800, 0x800, 0x40, 0x20 | 0x40);
            }
            pass[10] = ground;
            pass[11] = self.cone.visibility_pairs;
            for &stage in stages {
                let stage = if stage == 1 && reuse_points { LANDSCAPE_SUN_ONLY } else { stage };
                self.solve_landscape(pass, samples, stage);
            }
        }
        self.cone_dispatch(9, light_push, cone_line(light_voxels));
        self.memory_barrier(0x800, 0x800, 0x40, 0x20 | 0x40);
        let mut apron_push = light_push;
        apron_push[3] = 1;
        self.cone_dispatch(9, apron_push, cone_line(coarse_bricks * CONE_APRON_VOXELS));
        self.cone_stamp(1);
        // The clears below are transfers: order them after every compute read
        // and write of the work buffer before them, the light pass's included;
        // the field's new light is read by the passes after them.
        self.memory_barrier(0x800, 0x1000 | 0x800, 0x20 | 0x40, 0x1000 | 0x20);
        unsafe {
            (self.fns.cmd_fill_buffer)(self.cmd, self.cone.work.buffer, 0, CONE_CLEARED * 4, 0);
            (self.fns.cmd_fill_buffer)(self.cmd, self.cone.work.buffer, CONE_MAP_COUNT_AT * 4, CONE_MAP_COUNTERS * 4, 0);
            if maps_lamps > 0 && self.cone.maps_new {
                (self.fns.cmd_fill_buffer)(self.cmd, self.cone.work.buffer, maps_at * 4, (CONE_MAP_LIST + maps_lamps * CONE_MAP_LAMP_WORDS) * 4, 0);
            }
            (self.fns.cmd_update_buffer)(self.cmd, self.cone.work.buffer, CONE_MAP_HEAD_AT * 4, 44, map_head.as_ptr().cast::<c_void>());
            (self.fns.cmd_update_buffer)(
                self.cmd,
                self.cone.work.buffer,
                CONE_LAYOUT_AT * 4,
                (header.len() * 4) as u64,
                header.as_ptr().cast::<c_void>(),
            );
            (self.fns.cmd_update_buffer)(
                self.cmd,
                self.cone.work.buffer,
                CONE_PREV_LAYOUT_AT * 4,
                (prev_header.len() * 4) as u64,
                prev_header.as_ptr().cast::<c_void>(),
            );
            let merged = before.cones_at.map(|at| u32::try_from(at).unwrap_or(u32::MAX));
            (self.fns.cmd_update_buffer)(self.cmd, self.cone.work.buffer, CONE_MERGED_LAYOUT_AT * 4, 20, merged.as_ptr().cast::<c_void>());
            let gather = [u32::try_from(layout.gather_at).unwrap_or(u32::MAX), u32::try_from(layout.fill_at).unwrap_or(u32::MAX)];
            (self.fns.cmd_update_buffer)(self.cmd, self.cone.work.buffer, CONE_GATHER_LAYOUT_AT * 4, 8, gather.as_ptr().cast::<c_void>());
            let specular_at = [u32::try_from(layout.specular_at).unwrap_or(u32::MAX)];
            (self.fns.cmd_update_buffer)(self.cmd, self.cone.work.buffer, CONE_SPECULAR_LAYOUT_AT * 4, 4, specular_at.as_ptr().cast::<c_void>());
            let mut targets = [0u32; 6];
            for (word, at) in targets.iter_mut().zip(layout.targets_at.iter().chain(std::iter::once(&layout.seen_at))) {
                *word = u32::try_from(*at).unwrap_or(u32::MAX);
            }
            (self.fns.cmd_update_buffer)(self.cmd, self.cone.work.buffer, CONE_TARGET_LAYOUT_AT * 4, 24, targets.as_ptr().cast::<c_void>());
            (self.fns.cmd_fill_buffer)(self.cmd, self.cone.work.buffer, layout.seen_at * 4, layout.cap[0] * CONE_TARGETS * 4, 0);
            for c in 0..count as usize {
                (self.fns.cmd_fill_buffer)(self.cmd, self.cone.work.buffer, layout.hash_at[c] * 4, layout.hash[c] * CONE_HASH_WORDS * 4, 0);
                (self.fns.cmd_fill_buffer)(self.cmd, self.cone.work.buffer, layout.targets_at[c] * 4, layout.cap[c] * CONE_TARGETS * 4, 0);
            }

        }
        let compute = |gpu: &Self| gpu.memory_barrier(0x800, 0x800, 0x40, 0x20 | 0x40);
        let compute_ind = |gpu: &Self| gpu.memory_barrier(0x800, 0x800 | 0x2, 0x40, 0x20 | 0x40 | 0x1);
        self.memory_barrier(0x1000, 0x800, 0x1000, 0x20 | 0x40);
        let pixels = (w.div_ceil(8), h.div_ceil(8));
        // (The lamps are not written into the field's hash: the cascade-0
        // probes take them from the light grid, cone_lamp.comp.)
        self.cone_stamp(2);
        // Cascade 0 from the pixels, then each cascade from the one below it
        // (its compact first, so its probes are numbered).
        // The starts and probe insertion write disjoint ranges and share
        // the barrier below. Read current transforms, including moving roots.
        if cone.direct_lamps && u64::from(self.cone.scene_lights) > CONE_TARGETS {
            let lights = self.cone.scene_lights.min(CONE_INDEXED_LAMPS);
            self.cone_dispatch(7, push(0), (lights.div_ceil(4), 1));
        }
        self.cone_dispatch(0, push(0), pixels);
        compute(self);
        self.cone_stamp(3);
        // The world layer: probes on the surfaces around the eye no pixel covers.
        let mut world_push = push(0);
        world_push[11] = self.cone.frames;
        // The last frame before a new field takes over: every world probe,
        // not this frame's share. The new field's voxels take their light at
        // once from this frame's probes, and a face with none took the sun
        // alone: three quarters of the faces off screen lost their bounce
        // for that frame and the picture dipped (gate G).
        let world_full = self.cone.next_full || flushing;
        world_push[4] = u32::from(world_full);
        self.cone.prev_world_full = world_full && cone.world_layer;
        self.cone.light_flush = self.cone.light_flush.saturating_sub(1);
        self.cone.frames = self.cone.frames.wrapping_add(1);
        if cone.world_layer {
            self.cone_dispatch(10, world_push, cone_line(coarse_bricks * CONE_BRICK_VOXELS));
            compute(self);
        }
        self.cone_stamp(4);
        for c in 0..count {
            if c > 0 {
                self.cone_dispatch_indirect(8, push(c), CONE_IND_PROBES_AT + u64::from(c - 1) * 3);
            }
            self.cone_dispatch(1, push(c), cone_line(layout.hash[c as usize]));
            compute(self);
            let mut arg_push = push(c);
            arg_push[3] = 1;
            self.cone_dispatch(1, arg_push, (1, 1));
            compute_ind(self);
        }
        self.cone_stamp(5);
        // The chain pass also evaluates moonlight once per terminal probe.
        for c in 0..count {
            self.cone_dispatch_indirect(2, push(c), CONE_IND_PROBES_AT + u64::from(c) * 3);
        }
        self.cone_stamp(6);
        let trace = if self.cone.occluders.is_empty() || !crate::gate::guard(crate::gate::CONE_WALL_VISIBILITY) {
            CONE_TRACE_NO_OCCLUDERS
        } else {
            CONE_TRACE
        };
        for c in 0..5 {
            if c < count {
                let mut trace_push = push(c);
                trace_push[3] = self.cone.frames;
                // The trace uses the probe's stored LOD, so params.w carries
                // its visibility capacity in place of the pixel spacing.
                trace_push[7] = layout.visibility[c as usize];
                if same_geometry {
                    trace_push[8] |= CONE_REUSE_VISIBILITY;
                }
                trace_push[10] = ground;
                trace_push[11] = period;
                self.cone_dispatch_indirect(trace, trace_push, CONE_IND_CONES_AT + u64::from(c) * 3);
            }
            self.cone_stamp(7 + c);
        }
        for c in 0..count.saturating_sub(1) {
            self.cone_dispatch_indirect(4, push(c), CONE_IND_PROBES_AT + u64::from(c) * 3);
        }
        self.cone_stamp(12);
        // Every cascade's merged records, from the coarsest down (its own
        // are its merged ones), into the other half of the buffer: the
        // trace has kept what it keeps of last frame's records there.
        for c in (0..count).rev() {
            self.cone_dispatch_indirect(5, push(c), CONE_IND_CONES_AT + u64::from(c) * 3);
        }
        self.cone_stamp(13);
        // Each cascade-0 probe's rays at its lamp targets. Knockout only
        // ([`crate::gate::CONE_LAMP_FOLLOW`]): once, then never again.
        if write_lamps && (cone.direct_lamps || cone.bounce || cone.view == genos_scene::ConeView::LampMap) {
            // The unmapped lamp ray reads only the resident voxel field.
            // The live mesh and moving occluder tests still run this frame.
            let mut rays = push(0);
            if !fresh && prev[3] == 1 && self.cone.traced_point_key == Some(self.cone.point_key) {
                rays[9] = u32::try_from(before.probes_at[0]).unwrap_or(0);
                rays[11] = u32::try_from(before.seen_at).unwrap_or(0);
            }
            self.cone.traced_point_key = Some(self.cone.point_key);
            self.cone_dispatch_indirect(15, rays, CONE_IND_PROBES_AT);
            let active_lamps = maps_lamps.min(u64::from(self.cone.scene_lights));
            if active_lamps > 0 {
                // The lamps that moved, the tiles asked for, the tiles to
                // trace, their rays, then each probe's own share.
                self.diagnostics.pass(self.cmd, "lamp_maps");
                let mut map_push = push(0);
                self.cone_dispatch(16, map_push, cone_line(active_lamps));
                compute(self);
                for mode in 1..4 {
                    map_push[3] = mode;
                    self.cone_dispatch(16, map_push, cone_line(active_lamps * CONE_MAP_TILES));
                    compute(self);
                }
                map_push[3] = 4;
                self.cone_dispatch(16, map_push, (1, 1));
                compute_ind(self);
                let mut trace_push = push(0);
                trace_push[3] = u32::from(crate::gate::guard(crate::gate::CONE_DRAG_SHADOW));
                self.cone_dispatch_indirect(17, trace_push, CONE_IND_MAP_TRACE_AT);
                self.cone.maps_new = false;
            }
            let mut seen_push = push(0);
            seen_push[3] = 1;
            self.cone_dispatch_indirect(15, seen_push, CONE_IND_PROBES_AT);
            self.cone.lamps_frozen = true;
        } else {
            self.cone.traced_point_key = None;
        }
        self.cone_stamp(14);
        // The gather at one pixel of each square of `scale`, the resolve to
        // every pixel, the fill for the pixels with no match, then the
        // shadow-edge pixels' own sun rays.
        let scale = screen.scale;
        let pick = self.cone.pick.filter(|p| p[0] < w && p[1] < h).map_or(0, |p| {
            let [x, y] = cone_gather_pixel(p, scale, [w, h]);
            y * w + x + 1
        });
        let mut shade_push = push(0);
        shade_push[3] = pick;
        shade_push[11] = scale;
        self.cone_dispatch(6, shade_push, (w.div_ceil(scale).div_ceil(8), h.div_ceil(scale).div_ceil(8)));
        compute(self);
        self.cone_stamp(15);
        let mut spread_push = push(0);
        spread_push[3] = pick;
        spread_push[11] = scale;
        self.cone_dispatch(12, spread_push, pixels);
        compute(self);
        let mut list_args = push(0);
        list_args[3] = 2;
        self.cone_dispatch(1, list_args, (1, 1));
        compute_ind(self);
        self.cone_stamp(16);
        self.cone_dispatch_indirect(13, spread_push, CONE_IND_FILL_AT);
        self.cone_stamp(17);
        if cone.sun && matches!(view, 0 | 3 | 4) {
            self.cone_dispatch_indirect(11, push(0), CONE_IND_SUN_AT);
        }
        self.cone_stamp(18);
        // The metal pixels the resolve listed: one specular cone each. With
        // the specular light off none is listed and the pass is not run.
        if specular {
            let mut specular_push = push(0);
            specular_push[10] = ground;
            self.cone_dispatch_indirect(18, specular_push, CONE_IND_SPECULAR_AT);
        }
        self.cone_stamp(19);
        self.mark_cone_profile(true);
        self.cone.prev_eye = Some(self.cone.eye);
        self.cone.prev_planes = cone_frustum_planes(&self.cone.view_proj);
        self.cone.prev_clip = self.cone.field_clip;
    }

    /// Last frame's counts for each cascade. Waits for that frame. Empty
    /// when cone mode has not run.
    pub(crate) fn cone_stats(&mut self) -> Result<Vec<crate::ConeCascadeStats>, String> {
        let layout = self.cone.layout;
        let count = layout.count;
        if !self.cone.has_probe_data() || count == 0 {
            return Ok(Vec::new());
        }
        self.idle_device();
        let raw = self.copy_device_range(self.cone.work.buffer, 0, 64 * 4)?;
        let w = u32_words(&raw);
        let at = |i: usize| w.get(i).copied().unwrap_or(0);
        Ok((0..count)
            .map(|c| {
                let i = c as usize;
                let cap = u32::try_from(layout.cap[i]).unwrap_or(u32::MAX);
                let probes = at(i);
                crate::ConeCascadeStats {
                    probes,
                    cap,
                    dropped_compact: at(8 + i),
                    dropped_insert: at(32 + i),
                    cones_traced: at(16 + i),
                    cones_closed: at(24 + i),
                    cones_kept: at(56 + i),
                    seat_fallbacks: at(40 + i),
                }
            })
            .collect())
    }

    /// What the pixel at `x`, `y` read in the last frame's shade: its levels
    /// and, for each, the eight probes about it. The first call for a pixel
    /// sets it; the record is there after the next frame (`None` until then).
    pub(crate) fn cone_pick(&mut self, x: u32, y: u32) -> Result<Option<crate::ConePick>, String> {
        self.cone.pick = Some([x, y]);
        if !self.cone.has_probe_data() {
            return Ok(None);
        }
        self.idle_device();
        let words = CONE_PICK_HEAD + 2 * CONE_PICK_LEVEL;
        let all = CONE_PICK_UP_AT - usize::try_from(CONE_PICK_AT).unwrap_or(0) + 64;
        let up_at = CONE_PICK_UP_AT - usize::try_from(CONE_PICK_AT).unwrap_or(0);
        let w = u32_words(&self.copy_device_range(self.cone.work.buffer, CONE_PICK_AT * 4, u64::try_from(all * 4).unwrap_or(0))?);
        let dirs_at = CONE_PICK_DIRS_AT - usize::try_from(CONE_PICK_AT).unwrap_or(0);
        // The pick is of the pixel that gathers for this one's square.
        let dims = [self.lighting.dims[0], self.lighting.dims[1]];
        let [x, y] = cone_gather_pixel([x, y], self.cone.work_shape.2.scale.max(1), dims);
        let pixel = y * dims[0] + x + 1;
        if w.len() < words || w[0] != pixel {
            return Ok(None);
        }
        let f = |i: usize| f32::from_bits(w[i]);
        let f3 = |i: usize| [f(i), f(i + 1), f(i + 2)];
        let levels = (0..2)
            .map(|l| CONE_PICK_HEAD + l * CONE_PICK_LEVEL)
            .filter(|&at| w[at + 6] != 0)
            .map(|at| crate::ConePickLevel {
                own_up: (0..8)
                    .map(|j| up_at + (at - CONE_PICK_HEAD) / CONE_PICK_LEVEL * 32 + 4 * j)
                    .filter(|&i| f32::from_bits(w[i + 3]) >= 0.0)
                    .map(|i| ([f32::from_bits(w[i]), f32::from_bits(w[i + 1]), f32::from_bits(w[i + 2])], f32::from_bits(w[i + 3])))
                    .collect(),
                own_dirs: (0..CONE_PICK_DIRS)
                    .map(|k| dirs_at + (at - CONE_PICK_HEAD) / CONE_PICK_LEVEL * 2 * CONE_PICK_DIRS + 2 * k)
                    .map(|i| {
                        let (luma, open) = crate::cone_field::unpack_half2_pub(w[i]);
                        let way = w[i + 1].to_le_bytes().map(|b| f32::from(i8::from_le_bytes([b])) / 127.0);
                        crate::ConePickCone { way: [way[0], way[1], way[2]], luma, open }
                    })
                    .collect(),
                lod: w[at],
                kept: w[at + 1],
                own: [w[at + 2].cast_signed(), w[at + 3].cast_signed(), w[at + 4].cast_signed()],
                probes: (0..8)
                    .map(|k| at + 8 + k * CONE_PICK_PROBE)
                    .map(|r| crate::ConePickProbe {
                        state: match (w[r] & 1 != 0, w[r] & 2 != 0) {
                            (false, _) => crate::ConePickState::Absent,
                            (true, false) => crate::ConePickState::Unseated,
                            (true, true) => crate::ConePickState::Seated,
                        },
                        own: w[r] & 4 != 0,
                        surface: w[r] & 8 != 0,
                        probe: w[r + 1],
                        weight: f(r + 2),
                        passed: f(r + 3),
                        dark_dirs: w[r + 4],
                        lit_dirs: w[r + 9],
                        mean_luma: f(r + 5),
                        mean_open: f(r + 10),
                        outward_luma: f(r + 11),
                        seat: f3(r + 6),
                    })
                    .collect(),
            })
            .collect();
        Ok(Some(crate::ConePick {
            lo: w[1],
            hi: w[2],
            hi_weight: f(3),
            position: f3(4),
            normal: f3(7),
            face: w[10],
            field_sun: f(11),
            irradiance: f3(12),
            levels,
        }))
    }

    /// Lamp points that found no lamp-hash slot last frame. Waits for that frame.
    pub(crate) fn cone_lamp_drops(&mut self) -> Result<u32, String> {
        if !self.cone.has_probe_data() {
            return Ok(0);
        }
        self.idle_device();
        let raw = self.copy_device_range(self.cone.work.buffer, 48 * 4, 4)?;
        Ok(u32_words(&raw).first().copied().unwrap_or(0))
    }

    /// The lamp maps' tiles last frame, a level (coarsest first): those
    /// asked for whose lamp had moved, and those listed for tracing. Waits
    /// for that frame.
    pub(crate) fn cone_map_tiles(&mut self) -> Result<[[u32; CONE_MAP_LEVELS]; 2], String> {
        let mut out = [[0u32; CONE_MAP_LEVELS]; 2];
        if !self.cone.has_probe_data() {
            return Ok(out);
        }
        self.idle_device();
        let raw = self.copy_device_range(self.cone.work.buffer, (CONE_MAP_COUNT_AT + 1) * 4, 2 * CONE_MAP_LEVELS as u64 * 4)?;
        for (i, word) in u32_words(&raw).iter().enumerate().take(2 * CONE_MAP_LEVELS) {
            out[i / CONE_MAP_LEVELS][i % CONE_MAP_LEVELS] = *word;
        }
        Ok(out)
    }

    /// Pixels the resolve listed for the specular pass last frame (pixels
    /// with metal under the rough band). Waits for that frame.
    pub(crate) fn cone_specular_pixels(&mut self) -> Result<u32, String> {
        if !self.cone.has_probe_data() {
            return Ok(0);
        }
        self.idle_device();
        let raw = self.copy_device_range(self.cone.work.buffer, CONE_SPECULAR_COUNT_AT * 4, 4)?;
        Ok(u32_words(&raw).first().copied().unwrap_or(0))
    }

    /// Cascade `c`'s probes as last frame wrote them. Waits for that frame.
    pub(crate) fn cone_probes(&mut self, c: u32) -> Result<Vec<crate::ConeProbe>, String> {
        let layout = self.cone.layout;
        if !self.cone.has_probe_data() || c >= layout.count {
            return Ok(Vec::new());
        }
        self.idle_device();
        let head = u32_words(&self.copy_device_range(self.cone.work.buffer, 0, 8 * 4)?);
        let kept = u64::from(head.get(c as usize).copied().unwrap_or(0)).min(layout.cap[c as usize]);
        if kept == 0 {
            return Ok(Vec::new());
        }
        let at = self.cone.last_layout.probes_at[c as usize];
        let raw = self.copy_device_range(self.cone.work.buffer, at * 4, kept * CONE_PROBE_WORDS * 4)?;
        let w = u32_words(&raw);
        let stride = usize::try_from(CONE_PROBE_WORDS).unwrap_or(32);
        Ok(w.chunks_exact(stride)
            .map(|r| crate::ConeProbe {
                key: r[0],
                face: (r[0] >> 24) & 7,
                lod: r[1],
                cell: [r[4].cast_signed(), r[5].cast_signed(), r[6].cast_signed()],
                pixels: r[7],
                seat: [f32::from_bits(r[8]), f32::from_bits(r[9]), f32::from_bits(r[10])],
            })
            .collect())
    }

    fn destroy_cone(&mut self) {
        for slot in 0..2 {
            self.free_retired_field(slot);
        }
        for pipe in &mut self.cone.pipes {
            if !pipe.is_null() {
                unsafe { (self.fns.destroy_pipeline)(self.device, *pipe, std::ptr::null()) };
                *pipe = std::ptr::null_mut();
            }
        }
        for k in 0..6 {
            let mut old = std::mem::replace(
                match k {
                    0 => &mut self.cone.table,
                    1 => &mut self.cone.fine,
                    2 => &mut self.cone.records,
                    3 => &mut self.cone.coarse,
                    4 => &mut self.cone.landscape,
                    _ => &mut self.cone.work,
                },
                Buffer::empty(),
            );
            self.destroy_buffer(&mut old);
        }
        let mut next = std::mem::take(&mut self.cone.next);
        for buffer in &mut next {
            self.destroy_buffer(buffer);
        }
        if !self.cone.time_pool.is_null() {
            unsafe { (self.fns.destroy_query_pool)(self.device, self.cone.time_pool, std::ptr::null()) };
            self.cone.time_pool = std::ptr::null_mut();
            self.cone.profile_ready = [None; 2];
            self.cone.time_flight = None;
        }
        self.cone.next_full = false;
        self.cone.ready = false;
        self.cone.key = 0;
        self.cone.has_fine = false;
        self.cone.pending.clear();
        self.cone.landscape_capacity = 0;
        self.cone.dispatch = ConeFieldDispatch::default();
    }
}

#[cfg(test)]
mod cone_field_tests {
    use super::{cone_build, cone_clip_stale, cone_eye_ahead, CONE_UPLOAD_STEP};
    use crate::cone_field::{FIELD_FINEST, FIELD_LEVELS, WHOLE_FINEST};

    #[test]
    fn both_cascade_histories_fit_before_one_screen_of_scratch() {
        use super::{cone_layout, ConeScreen, CONE_GATHER_WORDS, CONE_REUSE_WORDS, CONE_START_WORDS, CONE_TARGETS, CONE_WORLD_CAP};
        for scale in 1..=4 {
            let screen = ConeScreen::new([1921, 1081, 0, 0], scale);
            let first = cone_layout(2, 5, screen.pixels(), 12, screen, true, CONE_WORLD_CAP);
            let small = cone_layout(2, 5, screen.pixels(), 12, screen, false, CONE_WORLD_CAP);
            assert_eq!(small.fill_at - small.gather_at, screen.cells() * CONE_GATHER_WORDS);
            let second = first.shifted(first.half_words);
            assert_eq!(first.seen_at + first.cap[0] * CONE_TARGETS, second.hash_at[0]);
            assert_eq!(second.seen_at + second.cap[0] * CONE_TARGETS, first.sun_at);
            for frame in [first, second] {
                assert_eq!(frame.sun_at + screen.pixels() + CONE_START_WORDS, frame.gather_at);
                let extra = if scale > 1 { CONE_REUSE_WORDS } else { 0 };
                assert_eq!(frame.gather_at + screen.cells() * (CONE_GATHER_WORDS + extra), frame.fill_at);
                assert_eq!(frame.header()[25..27], [0, 0]);
                assert_eq!(frame.fill_at + screen.pixels(), frame.specular_at);
                assert_eq!(frame.specular_at + screen.pixels(), first.words);
            }
        }
    }

    // Read the shader's lv[2*k + 1].w from the uploaded layout, after head.
    fn directory_widths(table: &[u8]) -> [u32; FIELD_LEVELS] {
        std::array::from_fn(|k| {
            let start = (4 + 8 * k + 7) * 4;
            u32::from_le_bytes(std::array::from_fn(|i| table[start + i]))
        })
    }

    #[test]
    fn light_dispatch_covers_each_surface_once_in_record_order() -> Result<(), String> {
        use crate::cone_field::{FieldVoxels, BRICK, FINE_RECORD};
        let room = genos_scene::load_str(include_str!("../../../examples/stress/scenes/room.rhai"))?;
        for fine in [false, true] {
            let field = FieldVoxels::around_eye(&room, None, [0.0, 6.0, -10.0], fine).brick();
            let (bytes, dispatch) = super::cone_field_bytes(&field);
            // The trace skips all six faces for an unseated voxel, aprons included.
            for (i, &seat) in field.coarse_seats.iter().enumerate() {
                if seat & 0x8000_0000 == 0 {
                    assert!(field.faces[..6].iter().all(|face| crate::cone_field::half_to_f32(face[i * 4 + 3]) == 0.0));
                }
            }
            let words = super::u32_words(&bytes[1][field.fine_bricks.len() * 4..]);
            assert_eq!(words[0] != 0, fine);
            assert_eq!(u64::from(words[1]), dispatch.light_voxels);
            assert_eq!(usize::try_from(words[1]).ok(), Some(words.len() - 2));
            let mut work = words[2..].iter();
            let mut records = 0;
            for (is_fine, origins) in [(true, &field.fine_origins), (false, &field.coarse_origins)] {
                let mut slot = 0;
                for &[x, y, z, level] in origins {
                    let lod = u8::try_from(level).map_err(|e| e.to_string())?;
                    for i in 0..BRICK.pow(3) {
                        let cell = [x * BRICK + i % BRICK, y * BRICK + i / BRICK % BRICK, z * BRICK + i / BRICK.pow(2)];
                        if is_fine {
                            if let Some(record) = field.record(lod, cell) {
                                assert_eq!(record, records * FINE_RECORD);
                                assert_eq!(work.next(), Some(&slot));
                                records += 1;
                            }
                        } else {
                            let [u, v, w] = field.atlas_voxel(lod, cell).ok_or("missing coarse brick")?;
                            let at = usize::try_from(u + field.atlas[0] * (v + field.atlas[1] * w)).map_err(|e| e.to_string())?;
                            if field.coarse_seats[at] != 0 {
                                assert_eq!(work.next(), Some(&slot));
                            }
                        }
                        slot += 1;
                    }
                }
            }
            assert_eq!(usize::try_from(words[0]).ok(), Some(records));
            assert_eq!(work.next(), None);
        }
        Ok(())
    }

    #[test]
    fn room_field_fits_in_one_upload() -> Result<(), String> {
        let room = genos_scene::load_str(include_str!("../../../examples/stress/scenes/room.rhai"))?;
        let field = cone_build(&room, None, [0.0, 6.0, -10.0], true, &crate::cone_field::Ground::default());
        let bytes = field.bytes.iter().map(Vec::len).sum::<usize>();
        assert!(field.dispatch.light_voxels > 0 && field.dispatch.coarse_bricks > 0);
        assert_eq!(directory_widths(&field.bytes[0]), [0; FIELD_LEVELS]);
        assert!(bytes <= CONE_UPLOAD_STEP, "Room field takes {bytes} bytes for a {CONE_UPLOAD_STEP} byte upload");
        Ok(())
    }

    #[test]
    fn sparse_16km_field_fits_in_one_upload() -> Result<(), String> {
        use std::fmt::Write;
        let mut script = include_str!("../../../examples/stress/scenes/room.rhai").to_owned();
        for x in [-8000, 8000] {
            for z in [-8000, 8000] {
                write!(script, "\nsolid(\"square\", {x}.0, {z}.0, 1.0, 0.4, 0.4, 0.4, 0.8, 1.0);").map_err(|e| e.to_string())?;
            }
        }
        let scene = genos_scene::load_str(&script)?;
        let field = cone_build(&scene, None, [0.0, 6.0, -10.0], true, &crate::cone_field::Ground::default());
        let bytes = field.bytes.iter().map(Vec::len).sum::<usize>();
        assert_eq!(field.dispatch.coarse_bricks, 484, "{}", field.report);
        let widths = directory_widths(&field.bytes[0]);
        let first = usize::from(WHOLE_FINEST - FIELD_FINEST);
        assert!(widths[..first].iter().all(|w| *w == 0));
        assert_eq!(widths[first], 501, "4,000 bricks and their borders");
        assert!(field.bytes[0].len() < 2 * 1024 * 1024, "{}", field.report);
        assert!(bytes <= CONE_UPLOAD_STEP, "16 km field takes {bytes} bytes for a {CONE_UPLOAD_STEP} byte upload");
        Ok(())
    }

    #[test]
    fn velocity_lead_keeps_stopped_eye_inside_clip_move_radius() {
        let eye = [14.5, 1.7, 23.5];
        let fast_walk = [-12.0, 0.0, -18.0];
        let built = cone_eye_ahead(eye, fast_walk, 1.5);
        assert!(
            !cone_clip_stale(built, eye),
            "velocity lead placed clip center {built:?} past CLIP_MOVE from stopped eye {eye:?}"
        );
    }
}

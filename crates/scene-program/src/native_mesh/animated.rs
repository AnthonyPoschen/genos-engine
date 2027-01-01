//! A temporary native actor in an existing world, driven by its authored animator.
use std::{collections::BTreeMap, ops::Range, path::Path, sync::Arc};

use genos_meshkernel::Mesh;
use genos_render::{BoneDualQuat, Bounds, DrawKind, SurfaceMark, World};
use genos_scene::{
    animator::{Animator, AnimatorDef},
    MeshSnapshot, SharedPoses, ViewChannel,
};

use super::{append, set_keys, CorrectedSkin, MeshDraw, Transform};
use crate::{
    mesh_snapshot::{native_snapshot, project_root, Rest},
    rig_bridge::{shared_clips_worn, Rig},
};

mod prepared;
pub use prepared::PreparedAnimatedMesh;

pub(crate) fn rest_pose(rig: &Rig) -> Rest {
    let rest_pose = rig.rest();
    (
        rest_pose
            .iter()
            .map(|j| [j.translation.x, j.translation.y, j.translation.z])
            .collect(),
        rest_pose
            .iter()
            .map(|j| [j.rotation.x, j.rotation.y, j.rotation.z, j.rotation.w])
            .collect(),
        rest_pose
            .iter()
            .map(|j| [j.scale.x, j.scale.y, j.scale.z])
            .collect(),
    )
}

pub(crate) fn bind_animator(
    mesh: &Mesh,
    root: &Path,
    rig: &Rig,
    clips: &[genos_load::Clip],
    worn: &BTreeMap<String, String>,
) -> Result<Animator, String> {
    let anim = mesh
        .links
        .anim
        .as_ref()
        .ok_or("the document names no animator (set_anim)")?;
    let text = std::fs::read_to_string(root.join(&anim.path))
        .map_err(|e| format!("{}: {e}", anim.path))?;
    let names: Vec<String> = clips.iter().map(|c| c.name.clone()).collect();
    let def = AnimatorDef::parse(&text, &names).map_err(|e| format!("{}: {e}", anim.path))?;
    let skeleton = match &mesh.links.skeleton {
        Some(sk) => {
            let text = std::fs::read_to_string(root.join(&sk.path))
                .map_err(|e| format!("{}: {e}", sk.path))?;
            Some(genos_assets::anim::Skeleton::from_json(
                &genos_mcp::json::parse(&text)?,
            )?)
        }
        None => None,
    };
    let groups = skeleton
        .as_ref()
        .map(|s| s.groups.clone())
        .unwrap_or_default();
    let joints: Vec<String> = rig
        .skeleton
        .joints()
        .iter()
        .map(|j| j.name.clone())
        .collect();
    let mut animator = Animator::bind(
        def,
        &joints,
        &groups,
        crate::mesh_snapshot::animation_settings(),
    )?;
    animator.set_skeleton(rig.skeleton.clone());
    // The skeleton's ranges of motion and share rules: the clamp, the look's chain and the probe.
    if let Some(skeleton) = &skeleton {
        animator.set_limits(crate::rig_bridge::limits_of(skeleton, &joints));
    }
    // The sockets with what the character wears: the outermost worn layer that gives one wins.
    // A surface socket is skinned by its anchor's bones, at its worn rest place.
    for socket in &genos_meshkernel::layers::resolved_sockets(mesh, worn) {
        let bones: Vec<(String, f64)> = match &socket.surface {
            Some(anchor) => genos_meshkernel::surface_socket::binding(mesh, anchor),
            None => socket.bone.iter().map(|b| (b.clone(), 1.0)).collect(),
        };
        let binding: Vec<(usize, genos_scene::Vec3, f32)> = bones
            .iter()
            .filter_map(|(name, w)| {
                let (&slot, bone) = (
                    rig.slot.get(name)?,
                    mesh.model.bones.iter().find(|b| &b.name == name)?,
                );
                let at = |k: usize| genos_math::f32_from_f64(socket.position[k] - bone.position[k]);
                Some((
                    slot,
                    genos_scene::Vec3::new(at(0), at(1), at(2)),
                    genos_math::f32_from_f64(*w),
                ))
            })
            .collect();
        animator.set_socket_skinned(&socket.name, binding);
    }
    // The clips' named curves (the feet's plant curves), by the clip's place in the source.
    for (clip, curve, keys) in crate::rig_bridge::clip_curves(mesh, root, worn) {
        if let Some(at) = clips
            .iter()
            .position(|c| c.name == clip)
            .and_then(|i| u16::try_from(i).ok())
        {
            animator.set_curve(at, &curve, keys);
        }
    }
    Ok(animator)
}

/// Prepared on a loading thread. No editor document or playback clock is shared.
#[derive(Clone)]
pub struct AnimatedMesh {
    shown: MeshSnapshot,
    positions: Vec<[f32; 3]>,
    motion: Motion,
}

#[derive(Clone)]
struct Motion {
    rig: Arc<Rig>,
    source: Arc<SharedPoses>,
    animator: Animator,
    sampled: Vec<genos_scene::JointTransform>,
    skin: CorrectedSkin,
    skin_dirty: bool,
    follows_body: bool,
    tick: u32,
    due: f64,
}

/// A temporary draw and its per-instance clock. Remove it before replacing the world.
pub struct AnimatedInstance {
    motion: Motion,
    objects: Range<usize>,
    bounds: Vec<Bounds>,
    palette: usize,
    // Only groups sampled off the world need a back buffer.
    pending: Vec<BoneDualQuat>,
    lods: Arc<[super::lod::Chain]>,
    surfaces: SurfaceMark,
    surface_start: usize,
    surface_end: usize,
}

impl AnimatedMesh {
    /// Load the default outfit, rig, clip sets and animation graph.
    ///
    /// # Errors
    /// Returns a diagnostic for invalid assets, links, skin bindings or animation graphs.
    pub fn load(path: &Path) -> Result<Self, String> {
        Self::load_wearing(path, &BTreeMap::new())
    }

    /// Load one actor with slot overrides. Unspecified slots keep their
    /// document defaults. Use `none` to clear an optional slot.
    ///
    /// # Errors
    /// As for [`Self::load`], or a slot or option is invalid.
    pub fn load_wearing(path: &Path, worn: &BTreeMap<String, String>) -> Result<Self, String> {
        let full = path
            .canonicalize()
            .map_err(|e| format!("{}: {e}", path.display()))?;
        let name = full
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or("mesh needs a file name")?;
        let root = project_root(Some(&full));
        let mut mesh = Mesh::load_file(&full)?;
        for (slot, option) in worn {
            mesh.set_active(slot, option)?;
        }
        let rig = Rig::from_mesh(&mesh)?;
        let mut clips = mesh
            .clips()
            .into_iter()
            .map(|c| rig.clip_of(c))
            .collect::<Result<Vec<_>, _>>()?;
        let (linked, errors) = shared_clips_worn(&mesh, &root, worn);
        if !errors.is_empty() {
            return Err(errors.join(", "));
        }
        for (_, clip) in linked {
            if !clips.iter().any(|c| c.name == clip.name) {
                clips.push(rig.clip_of(&clip)?);
            }
        }
        let animator = bind_animator(&mesh, &root, &rig, &clips, worn)?;
        let snapshot = native_snapshot(&mesh, name, 0, Some(&full), false);
        let (mut shown, positions) =
            snapshot.outfit(worn, &std::collections::BTreeSet::new(), None);
        let skin = CorrectedSkin::prepare(&mut shown)?;
        let (translations, rotations, scales) = rest_pose(&rig);
        let motion = Motion {
            source: Arc::new(SharedPoses::new(clips, translations, rotations, scales)),
            rig: Arc::new(rig),
            animator,
            sampled: Vec::new(),
            skin,
            skin_dirty: false,
            follows_body: false,
            tick: 0,
            due: 1.0,
        };
        Ok(Self {
            shown,
            positions,
            motion,
        })
    }

    /// Model-space vertices of the selected outfit before skinning.
    #[must_use]
    pub fn rest_positions(&self) -> &[[f32; 3]] {
        &self.positions
    }

    /// Attach with GPU evaluation of post-skin vertex corrections. Copies
    /// share the same immutable table and retain independent driver palettes.
    ///
    /// # Errors
    /// Invalid corrective table or an error from [`Self::attach`].
    pub fn attach_gpu(mut self, world: &mut World) -> Result<AnimatedInstance, String> {
        let table = self.motion.skin.prepare_gpu()?;
        let actor = self.attach(world)?;
        if let Some(table) = table {
            world.correctives.insert(actor.palette, Arc::new(table));
        }
        Ok(actor)
    }

    /// Upload the selected outfit once. Use the returned handle with this world only.
    ///
    /// # Errors
    /// The mesh has no drawable skinned triangles or the first pose cannot be sampled.
    pub fn attach(self, world: &mut World) -> Result<AnimatedInstance, String> {
        let draw = MeshDraw {
            snapshot: &self.shown,
            rest_positions: &self.positions,
            material: genos_scene::PreviewMaterial::default(),
            channel: ViewChannel::Lit,
        };
        if !super::use_gpu_skinning(&draw) {
            return Err("missing skinned rest positions".into());
        }
        let start = world.objects.len();
        let palette = world.skins.len();
        let surface_start = world.surfaces.len();
        let surfaces = world.mark_surfaces();
        let _ = append(world, &draw, &set_keys(&self.shown));
        let mut actor = AnimatedInstance {
            motion: self.motion,
            objects: start..world.objects.len(),
            bounds: world.objects[start..].iter().map(|o| o.bounds).collect(),
            palette,
            pending: Vec::new(),
            lods: world.objects[start..].iter().map(|o| super::lod::Chain::new(&o.kind)).collect(),
            surfaces,
            surface_start,
            surface_end: world.surfaces.len(),
        };
        if let Err(error) = actor.update(world, 0.0, Transform::IDENTITY, false) {
            actor.remove(world);
            return Err(error);
        }
        Ok(actor)
    }
}

impl AnimatedInstance {
    /// Select shared bind geometry without replacing the pose, material or palette.
    ///
    /// # Errors
    /// The animated draws were removed from the world.
    pub fn select_lod(&self, world: &mut World, level: super::SkinLod) -> Result<(), String> {
        let draws = world.objects.get_mut(self.objects.clone()).ok_or("lost animated draw")?;
        for (draw, chain) in draws.iter_mut().zip(self.lods.iter()) {
            chain.select(&mut draw.kind, level);
        }
        Ok(())
    }

    /// Match newly attached layers against the first layer before duplicating
    /// the outfit. Copies inherit the map. Each frame still checks the pose.
    pub fn share_correctives(layers: &[Self], world: &mut World) -> usize {
        let Some((body, clothing)) = layers.split_first() else { return 0 };
        let Some(source) = world.correctives.get(&body.palette).cloned() else { return 0 };
        clothing.iter().filter(|layer| {
            world.correctives.get_mut(&layer.palette)
                .and_then(Arc::get_mut)
                .is_some_and(|table| table.share_with(&source))
        }).count()
    }

    /// Bind clothing to the first layer's visual skeleton. Only pass layers
    /// driven by the same controls and pose edits. Keep independent attachments
    /// outside this slice. Clothing can omit trailing attachment joints.
    /// Rig, graph and clip mismatches retain their own clock.
    /// Bind once on assembly, then sample the whole group together.
    ///
    /// Returns the number of layers that now follow the first.
    pub fn share_skeleton(layers: &mut [Self]) -> usize {
        let Some((body, clothing)) = layers.split_first_mut() else { return 0 };
        let source = &body.motion;
        let mut followers = 0;
        for layer in clothing {
            let target = &mut layer.motion;
            if (!Arc::ptr_eq(&target.rig, &source.rig) && !source.rig.covers(&target.rig))
                || target.animator.def != source.animator.def
                || (!Arc::ptr_eq(&target.source, &source.source) && !target.source.can_follow(&source.source))
            {
                continue;
            }
            target.follows_body = true;
            target.rig = Arc::clone(&source.rig);
            target.source = Arc::clone(&source.source);
            followers += 1;
        }
        followers
    }

    /// Only drivers advance an animation graph. Followers retain their own
    /// sockets and receive the driver's final joint pose and bone transforms.
    #[must_use]
    pub fn drives_pose(&self) -> bool {
        !self.motion.follows_body
    }

    /// Draws owned by this instance, in material order.
    #[must_use]
    pub fn objects(&self) -> Range<usize> {
        self.objects.clone()
    }

    /// Select whether to add pose-space offsets on the next sample.
    /// Ordinary joint blending remains active at every detail level.
    pub fn set_correctives_enabled(&mut self, enabled: bool) {
        self.motion.skin_dirty |= self.motion.skin.set_enabled(enabled);
    }

    /// Start a hidden copy at this actor's current animation state. The copy
    /// has its own clock and palette. Remove copies in reverse creation order.
    ///
    /// # Errors
    /// The source draw or its palette is missing from this world.
    pub fn duplicate(&self, world: &mut World) -> Result<Self, String> {
        let parts = world
            .objects
            .get(self.objects.clone())
            .ok_or("lost animated draw")?;
        if !parts
            .iter()
            .all(|o| matches!(&o.kind, DrawKind::SkinnedMesh {skin,..} if *skin==self.palette))
        {
            return Err("different animated draw".into());
        }
        let bones = world
            .skins
            .get(self.palette)
            .ok_or("missing animated mesh skin")?
            .clone();
        let palette = world.skins.len();
        world.skins.push(bones);
        if let Some(table) = world.correctives.get(&self.palette).cloned() {
            world.correctives.insert(palette, table);
        }
        let start = world.objects.len();
        world.objects.extend_from_within(self.objects.clone());
        world.clear_texture_group(start..world.objects.len());
        for object in &mut world.objects[start..] {
            object.hidden = true;
            if let DrawKind::SkinnedMesh { skin, .. } = &mut object.kind {
                *skin = palette;
            }
        }
        Ok(Self {
            motion: self.motion.clone(),
            objects: start..world.objects.len(),
            bounds: self.bounds.clone(),
            palette,
            pending: Vec::new(),
            lods: self.lods.clone(),
            surfaces: world.mark_surfaces(),
            surface_start: world.surfaces.len(),
            surface_end: world.surfaces.len(),
        })
    }

    pub fn animator_mut(&mut self) -> &mut Animator {
        &mut self.motion.animator
    }

    /// Advance at the simulation tick rate and move the resident draw without rebuilding vertices.
    ///
    /// # Errors
    /// The world lost the actor or the rig returned an invalid palette.
    pub fn update(
        &mut self,
        world: &mut World,
        seconds: f32,
        transform: Transform,
        visible: bool,
    ) -> Result<(), String> {
        self.advance(
            world,
            seconds,
            transform,
            visible,
            None::<fn(&mut Animator)>,
        )
    }

    /// Edit the sampled pose once before skinning, even between simulation ticks.
    /// Each edit starts from the unadjusted pose. Use [`Animator::playing`] for
    /// clip time and [`Animator::pose_mut`] for local joint transforms.
    ///
    /// # Errors
    /// The world lost the actor or the rig returned an invalid palette.
    pub fn update_with_pose(
        &mut self,
        world: &mut World,
        seconds: f32,
        transform: Transform,
        visible: bool,
        adjust: impl FnOnce(&mut Animator),
    ) -> Result<(), String> {
        self.advance(world, seconds, transform, visible, Some(adjust))
    }

    fn advance(
        &mut self,
        world: &mut World,
        seconds: f32,
        transform: Transform,
        visible: bool,
        adjust: Option<impl FnOnce(&mut Animator)>,
    ) -> Result<(), String> {
        let palette = world
            .skins
            .get_mut(self.palette)
            .ok_or("missing animated mesh skin")?;
        self.pending.clear();
        self.motion.sample(seconds, adjust, palette)?;
        self.place(world, transform, visible)?;
        world.clear_texture_group(self.objects.clone());
        Ok(())
    }

    /// Evaluate a layered actor on a worker without borrowing its world. Each
    /// adjustment sees its own sampled pose. Index zero is the last attached
    /// layer, so an attachment can drive corrections on earlier layers.
    /// Followers skip the callback and inherit the body's final adjustments.
    /// Callback indices always refer to the original reverse layer order.
    /// Follow with [`Self::present_group`] on the world owner.
    ///
    /// # Errors
    /// The rig returned an invalid palette or lost its bound skeleton.
    pub fn sample_group(
        layers: &mut [Self],
        seconds: f32,
        mut adjust: impl FnMut(usize, &mut Animator),
    ) -> Result<(), String> {
        let Some((body, layers)) = layers.split_first_mut() else { return Ok(()) };
        if !body.drives_pose() {
            return Err("missing skeleton driver at start of group".into());
        }
        for (index, layer) in layers.iter_mut().rev().enumerate() {
            if layer.drives_pose() {
                layer.motion.sample(
                    seconds,
                    Some(|animator: &mut Animator| adjust(index, animator)),
                    &mut layer.pending,
                )?;
            }
        }
        let palette = body.motion.sample(
            seconds,
            Some(|animator: &mut Animator| adjust(layers.len(), animator)),
            &mut body.pending,
        )?.ok_or("missing sampled body palette")?;
        for layer in layers.iter_mut().filter(|layer| !layer.drives_pose()) {
            if !Arc::ptr_eq(&layer.motion.rig, &body.motion.rig) {
                return Err("clothing attached to a different skeleton".into());
            }
            let (_, pose) = layer.motion.animator.pose_mut().ok_or("missing clothing skeleton")?;
            let count = pose.len();
            pose.copy_from_slice(&body.motion.animator.pose()[..count]);
            layer.motion.skin.update(&palette.dual_quats[..count], &mut layer.pending)?;
            layer.motion.skin_dirty = false;
        }
        Ok(())
    }

    /// Swap worker-built palettes into the world and place the actor.
    /// Without a new sample, only the transform and visibility change.
    /// All layers, including independent attachments, share a texture footprint.
    ///
    /// # Errors
    /// The world lost a mesh draw or palette.
    pub fn present_group(
        layers: &mut [Self],
        world: &mut World,
        transform: Transform,
        visible: bool,
    ) -> Result<(), String> {
        let leader = layers.iter().find_map(|layer| layer.objects.clone().next());
        for layer in layers {
            if !layer.pending.is_empty() {
                let palette = world
                    .skins
                    .get_mut(layer.palette)
                    .ok_or("missing animated mesh skin")?;
                std::mem::swap(palette, &mut layer.pending);
                layer.pending.clear();
            }
            layer.place(world, transform, visible)?;
            if let Some(leader) = leader {
                world.set_texture_group(layer.objects.clone(), leader)?;
            }
        }
        Ok(())
    }

    /// Advance and place the layers of one actor on the world owner.
    /// Adjustments follow the same order as [`Self::sample_group`].
    ///
    /// # Errors
    /// The world lost an actor or the rig returned an invalid palette.
    pub fn update_group(
        layers: &mut [Self],
        world: &mut World,
        seconds: f32,
        transform: Transform,
        visible: bool,
        adjust: impl FnMut(usize, &mut Animator),
    ) -> Result<(), String> {
        Self::sample_group(layers, seconds, adjust)?;
        Self::present_group(layers, world, transform, visible)
    }

    fn place(&self, world: &mut World, transform: Transform, visible: bool) -> Result<(), String> {
        let matrix = transform.pose();
        let parts = world
            .objects
            .get_mut(self.objects.clone())
            .ok_or("lost animated draw")?;
        for (obj, bounds) in parts.iter_mut().zip(&self.bounds) {
            let DrawKind::SkinnedMesh { pose, skin, .. } = &mut obj.kind else {
                return Err("expected skinned draw".into());
            };
            if *skin != self.palette {
                return Err("different animated draw".into());
            }
            *pose = matrix;
            obj.hidden = !visible;
            let (low, high) = super::spawn::extents(*bounds);
            obj.bounds = crate::placed::world_bounds(pose, low, high);
        }
        Ok(())
    }

    /// Release the preview's append-only resources. Preserve any later scene additions.
    pub fn remove(self, world: &mut World) {
        let Some(parts) = world.objects.get_mut(self.objects.clone()) else {
            return;
        };
        if !parts
            .iter()
            .all(|o| matches!(&o.kind, DrawKind::SkinnedMesh {skin,..} if *skin==self.palette))
        {
            return;
        }
        for part in parts {
            part.hidden = true;
        }
        world.clear_texture_group(self.objects.clone());
        if world.objects.len() != self.objects.end {
            return;
        }
        world.objects.truncate(self.objects.start);
        if world.skins.len() == self.palette + 1 {
            world.skins.pop();
            world.correctives.remove(&self.palette);
        }
        if world.surfaces.len() == self.surface_end {
            world.restore_surfaces(self.surfaces);
        }
    }
}

impl Motion {
    fn sample(
        &mut self,
        seconds: f32,
        adjust: Option<impl FnOnce(&mut Animator)>,
        palette: &mut Vec<BoneDualQuat>,
    ) -> Result<Option<crate::rig_bridge::Palette>, String> {
        let m = self;
        if m.follows_body {
            return Err("sample a skeleton follower with its group".into());
        }
        let elapsed = seconds.clamp(0.0, 1.0);
        m.due += f64::from(elapsed) * f64::from(genos_scene::SIM_HZ);
        let restore = !m.sampled.is_empty();
        if restore {
            let (_, pose) = m.animator.pose_mut().ok_or("missing bound skeleton")?;
            pose.copy_from_slice(&m.sampled);
            m.sampled.clear();
        }
        let tick = m.due >= 1.0;
        if tick {
            m.animator.set_frame_dt(elapsed);
            while m.due >= 1.0 {
                let _ = m.animator.tick_shared(
                    &m.source,
                    genos_scene::AnimFrame {
                        tick: m.tick,
                        distance_m: 1.0,
                    },
                );
                m.tick = m.tick.wrapping_add(1);
                m.due -= 1.0;
            }
        }
        let changed = tick || restore || adjust.is_some();
        if let Some(adjust) = adjust {
            m.sampled.extend_from_slice(m.animator.pose());
            adjust(&mut m.animator);
        }
        if changed || m.skin_dirty {
            let pose = m.rig.palette(m.animator.pose())?;
            m.skin.update(&pose.dual_quats, palette)?;
            m.skin_dirty = false;
            return Ok(Some(pose));
        }
        Ok(None)
    }
}

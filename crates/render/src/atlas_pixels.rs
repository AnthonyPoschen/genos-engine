//! Shared CPU texels. Editing a mapped atlas materializes an owned copy.
use std::sync::Arc;

#[derive(Clone, Debug)]
pub struct AtlasPixels(Arc<Storage>);

#[derive(Debug)]
enum Storage {
    Owned(Vec<u8>),
    #[cfg(all(target_os = "linux", target_pointer_width = "64"))]
    Mapped(linux::Mapping),
}

impl Default for AtlasPixels {
    fn default() -> Self {
        Vec::new().into()
    }
}
impl From<Vec<u8>> for AtlasPixels {
    fn from(bytes: Vec<u8>) -> Self {
        Self(Arc::new(Storage::Owned(bytes)))
    }
}
impl std::ops::Deref for AtlasPixels {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        match self.0.as_ref() {
            Storage::Owned(bytes) => bytes,
            #[cfg(all(target_os = "linux", target_pointer_width = "64"))]
            Storage::Mapped(map) => map.bytes(),
        }
    }
}
impl PartialEq for AtlasPixels {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || self[..] == other[..]
    }
}
impl AtlasPixels {
    #[must_use]
    pub fn as_slice(&self) -> &[u8] {
        self
    }
    pub(crate) fn into_vec(self) -> Vec<u8> {
        match Arc::try_unwrap(self.0) {
            Ok(Storage::Owned(data)) => data,
            #[cfg(all(target_os = "linux", target_pointer_width = "64"))]
            Ok(Storage::Mapped(map)) => map.bytes().to_vec(),
            Err(shared) => Self(shared).to_vec(),
        }
    }
    pub(crate) fn make_mut(&mut self) -> &mut Vec<u8> {
        if !matches!(Arc::get_mut(&mut self.0), Some(Storage::Owned(_))) {
            *self = self.to_vec().into();
        }
        match Arc::get_mut(&mut self.0) {
            Some(Storage::Owned(bytes)) => bytes,
            _ => unreachable!("unique owned pixels"),
        }
    }
}
#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
use genos_load::page_file as linux;

use crate::{Bounds, DrawKind, World};
use std::sync::mpsc;
pub(crate) const PAGE: usize = 64 * 1024;

struct Plan {
    pixels: AtlasPixels,
    pages: PagePlan,
}

pub(crate) struct PagePlan {
    spans: Vec<std::ops::Range<usize>>,
    active: Vec<bool>,
    wanted: Vec<bool>,
}

impl Plan {
    fn build(
        atlas: &mut crate::MaterialAtlas,
        rects: impl Iterator<Item = [u32; 4]>,
    ) -> Option<Self> {
        if atlas.rgba.len() < 16 * 1024 * 1024 || atlas.block_format != 0 {
            return None;
        }
        atlas.rgba.map_file()?;
        let count = atlas.rgba.len().div_ceil(PAGE);
        let pitch = usize::try_from(atlas.width).ok()?.checked_mul(4)?;
        let spans = rects
            .map(|[_, y, w, h]| {
                if w == 0 || h == 0 {
                    return 0..0;
                }
                let row = |r: u32| {
                    usize::try_from(r)
                        .unwrap_or(usize::MAX)
                        .saturating_mul(pitch)
                        .min(atlas.rgba.len())
                };
                row(y) / PAGE..row(y.saturating_add(h)).div_ceil(PAGE)
            })
            .collect();
        Some(Self {
            pixels: atlas.rgba.clone(),
            pages: PagePlan::new(count, spans),
        })
    }

    fn update(&mut self, distances: &[f32], radius: f32, sweep: bool) -> (usize, usize, usize) {
        self.pages.update(distances, radius, sweep, |a, b, warm| {
            self.pixels.advise(a, b, warm)
        })
    }
}

pub(crate) fn nearest_uses(
    distances: &mut [f32],
    uses: &[(usize, Bounds)],
    eye: [f32; 3],
    radius: f32,
) {
    for &(slot, b) in uses {
        let gap = |i: usize| ((eye[i] - b.center[i]).abs() - b.half[i]).max(0.);
        let x = gap(0);
        if x <= radius + 1024. {
            distances[slot] = distances[slot].min(x.hypot(gap(2)));
        }
    }
}

impl PagePlan {
    pub(crate) fn new(count: usize, spans: Vec<std::ops::Range<usize>>) -> Self {
        Self {
            spans,
            active: vec![false; count],
            wanted: vec![false; count],
        }
    }

    pub(crate) fn update(
        &mut self,
        distances: &[f32],
        radius: f32,
        sweep: bool,
        advise: impl Fn(usize, usize, bool) -> bool,
    ) -> (usize, usize, usize) {
        self.wanted.fill(false);
        for (span, &distance) in self.spans.iter().zip(distances) {
            if distance <= radius + 512. {
                self.wanted[span.clone()].fill(true);
            } else if distance <= radius + 1024. {
                for (want, &old) in self.wanted[span.clone()]
                    .iter_mut()
                    .zip(&self.active[span.clone()])
                {
                    *want |= old;
                }
            }
        }
        let mut loaded = 0;
        let mut released = 0;
        for warm in [true, false] {
            let change =
                |i: usize| self.wanted[i] == warm && (self.active[i] != warm || (sweep && !warm));
            let mut i = 0;
            while i < self.active.len() {
                if !change(i) {
                    i += 1;
                    continue;
                }
                let start = i;
                while i < self.active.len() && change(i) {
                    i += 1;
                }
                if !advise(start * PAGE, i * PAGE, warm) {
                    eprintln!("terrain page advice failed");
                }
                let changed = self.active[start..i]
                    .iter()
                    .filter(|&&old| old != warm)
                    .count()
                    * PAGE;
                if warm {
                    loaded += changed;
                } else {
                    released += changed;
                }
            }
        }
        std::mem::swap(&mut self.active, &mut self.wanted);
        (
            self.active.iter().filter(|&&x| x).count() * PAGE,
            loaded,
            released,
        )
    }
}

impl AtlasPixels {
    #[cfg(all(target_os = "linux", target_pointer_width = "64"))]
    fn map_file(&mut self) -> Option<()> {
        match linux::Mapping::new(self) {
            Ok(m) => {
                self.0 = Arc::new(Storage::Mapped(m));
                Some(())
            }
            Err(e) => {
                eprintln!("texture streaming unavailable: {e}");
                None
            }
        }
    }
    #[cfg(not(all(target_os = "linux", target_pointer_width = "64")))]
    fn map_file(&mut self) -> Option<()> {
        None
    }
    fn advise(&self, start: usize, end: usize, warm: bool) -> bool {
        #[cfg(not(all(target_os = "linux", target_pointer_width = "64")))]
        let _ = (start, end, warm);
        match self.0.as_ref() {
            #[cfg(all(target_os = "linux", target_pointer_width = "64"))]
            Storage::Mapped(map) => map.advise(start, end, warm),
            Storage::Owned(_) => false,
        }
    }
}

type Atlases = [crate::MaterialAtlas; 2];
type Position = ([f32; 3], bool);

/// Background paging for the terrain portion of the material atlases.
pub struct TextureStream {
    build: mpsc::SyncSender<Atlases>,
    ready: mpsc::Receiver<Atlases>,
    requests: mpsc::SyncSender<Position>,
    keys: [u64; 2],
    stable: usize,
    last: Option<[f32; 3]>,
}

impl TextureStream {
    pub fn open(world: &World, first: usize, cells: u16) -> Option<Self> {
        if !cfg!(all(target_os = "linux", target_pointer_width = "64")) {
            return None;
        }
        let mut fixed = vec![f32::INFINITY; world.surfaces.len()];
        let mut uses: Vec<(usize, Bounds)> = Vec::new();
        for (i, obj) in world.objects.iter().enumerate() {
            if let DrawKind::Mesh {
                surface: Some(s), ..
            }
            | DrawKind::SkinnedMesh {
                surface: Some(s), ..
            } = &obj.kind
            {
                if *s >= fixed.len() {
                    continue;
                }
                if i < first {
                    fixed[*s] = 0.;
                } else {
                    uses.push((*s, obj.bounds));
                }
            }
        }
        for (s, d) in world.surfaces.iter().zip(&mut fixed) {
            if s.material_flags & crate::MAT_TERRAIN != 0 {
                *d = 0.;
            }
        }

        let rects: Vec<_> = world.surfaces.iter().map(|s| [s.color, s.normal]).collect();
        let radius = f32::from(cells) * 256.;
        let (build, sources) = mpsc::sync_channel::<Atlases>(1);
        let (tx, ready) = mpsc::channel();
        let (requests, rx) = mpsc::sync_channel::<Position>(1);
        std::thread::Builder::new()
            .name("terrain textures".into())
            .spawn(move || {
                let mut distances = fixed.clone();
                let mut plans = Vec::new();
                for (eye, mut sweep) in rx {
                    if let Ok(mut images) = sources.try_recv() {
                        plans.clear();
                        for (i, atlas) in images.iter_mut().enumerate() {
                            if let Some(plan) = Plan::build(atlas, rects.iter().map(|r| r[i])) {
                                plans.push(plan);
                            }
                        }
                        if !plans.is_empty() && tx.send(images).is_err() {
                            break;
                        }
                        sweep = true;
                    }
                    distances.copy_from_slice(&fixed);
                    nearest_uses(&mut distances, &uses, eye, radius);
                    let mut target = 0;
                    let mut load = 0;
                    let mut drop_bytes = 0;
                    for plan in &mut plans {
                        let (n, l, d) = plan.update(&distances, radius, sweep);
                        target += n;
                        load += l;
                        drop_bytes += d;
                    }
                    if load + drop_bytes > 0 {
                        eprintln!(
                            "texture_stream target={target} prefetch={load} release={drop_bytes}"
                        );
                    }
                }
            })
            .ok()?;
        Some(Self {
            build,
            ready,
            requests,
            keys: [0; 2],
            stable: 0,
            last: None,
        })
    }

    pub fn update(&mut self, world: &mut World, eye: [f32; 3]) {
        let keys = [world.color_atlas.key, world.normal_atlas.key];
        if self.keys != keys {
            self.keys = keys;
            self.stable = 0;
            self.last = None;
        }
        while let Ok([color, normal]) = self.ready.try_recv() {
            if [color.key, normal.key] == keys {
                world.color_atlas.rgba = color.rgba;
                world.normal_atlas.rgba = normal.rgba;
            }
        }
        self.stable += 1;
        if self.stable < 8 {
            return;
        }
        if self.stable == 8
            && self
                .build
                .try_send([world.color_atlas.clone(), world.normal_atlas.clone()])
                .is_err()
        {
            self.stable -= 1;
            return;
        }
        let sweep = self.stable.is_multiple_of(240);
        if !sweep
            && self
                .last
                .is_some_and(|last| (eye[0] - last[0]).abs().max((eye[2] - last[2]).abs()) < 32.)
        {
            return;
        }
        if self.requests.try_send((eye, sweep)).is_ok() {
            self.last = Some(eye);
        }
    }
}

#[cfg(all(test, target_os = "linux", target_pointer_width = "64"))]
mod tests {
    use super::*;
    #[test]
    fn shared_pages_follow_nearest_use_and_survive_eviction_and_edit() {
        let data: Vec<u8> = (0u8..251).cycle().take(16 << 20).collect();
        let mut atlas = crate::MaterialAtlas::from_rgba(4096, 1024, data.clone());
        let mut plan = Plan::build(
            &mut atlas,
            [[0, 0, 2048, 4], [2048, 0, 2048, 4], [0, 4, 4096, 4]].into_iter(),
        )
        .expect("temporary atlas");
        let radius = 2560.;
        let far = 4000.;
        assert_eq!(
            plan.update(&[far, 3072., far], radius, true),
            (PAGE, PAGE, 0)
        );
        assert_eq!(
            plan.update(&[3584., far, 0.], radius, false),
            (2 * PAGE, PAGE, 0)
        );
        assert_eq!(
            plan.update(&[3585., far, far], radius, false),
            (0, 0, 2 * PAGE)
        );
        assert_eq!(plan.update(&[0., far, far], radius, false), (PAGE, PAGE, 0));
        assert_eq!(atlas.rgba.as_slice(), data);
        let original = atlas.clone();
        atlas.rgba.make_mut()[0] = 255;
        assert_eq!(original.rgba.as_slice(), data);
        assert_eq!(atlas.rgba[0], 255);
    }
}

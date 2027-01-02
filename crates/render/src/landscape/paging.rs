//! Only the CPU upload source is paged. The GPU keeps the full tree at stable offsets.
use crate::World;
#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
use genos_load::page_file::Mapping;
use std::sync::{mpsc, Arc};

#[derive(Debug)]
pub(crate) enum Tree {
    Owned(Box<[u32]>),
    #[cfg(all(target_os = "linux", target_pointer_width = "64"))]
    Mapped(Arc<Mapping>, std::ops::Range<usize>),
}

impl Tree {
    pub(crate) fn words(&self) -> &[u32] {
        match self {
            Self::Owned(words) => words,
            #[cfg(all(target_os = "linux", target_pointer_width = "64"))]
            Self::Mapped(file, range) => {
                let bytes = &file.bytes()[range.clone()];
                // SAFETY: Each native u32 pattern is valid. The file is immutable,
                // page aligned, and contains only complete four-byte words.
                let (head, words, tail) = unsafe { bytes.align_to::<u32>() };
                assert!(head.is_empty() && tail.is_empty());
                words
            }
        }
    }
}

/// Camera requests for the terrain shadow upload cache.
pub struct ShadowStream {
    requests: mpsc::SyncSender<([f32; 3], bool)>,
    last: Option<[f32; 3]>,
    frames: usize,
}

impl ShadowStream {
    #[cfg(not(all(target_os = "linux", target_pointer_width = "64")))]
    pub fn open(_: &mut World, _: usize, _: u16) -> Option<Self> {
        None
    }

    #[cfg(all(target_os = "linux", target_pointer_width = "64"))]
    pub fn open(world: &mut World, first: usize, cells: u16) -> Option<Self> {
        if cells == 0 {
            return None;
        }
        match linux::open(world, first, cells, 16 << 20) {
            Ok(stream) => stream,
            Err(e) => {
                eprintln!("shadow streaming unavailable: {e}");
                None
            }
        }
    }

    pub fn update(&mut self, eye: [f32; 3]) {
        self.frames += 1;
        // Give the initial upload time to finish. Reclaim cold pages again
        // after occasional full uploads such as a renderer reset.
        if self.frames < 8 {
            return;
        }
        let sweep = self.last.is_none() || self.frames.is_multiple_of(240);
        if !sweep
            && self
                .last
                .is_some_and(|p| (p[0] - eye[0]).abs().max((p[2] - eye[2]).abs()) < 32.)
        {
            return;
        }
        if self.requests.try_send((eye, sweep)).is_ok() {
            self.last = Some(eye);
        }
    }
}

#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
mod linux {
    use super::{mpsc, Arc, Mapping, ShadowStream, Tree, World};
    use crate::atlas_pixels::{nearest_uses, PagePlan, PAGE};
    use std::{
        collections::HashMap,
        io::{self, Write},
    };

    pub(super) fn open(
        world: &mut World,
        first: usize,
        cells: u16,
        minimum: usize,
    ) -> io::Result<Option<ShadowStream>> {
        let mut ids = HashMap::new();
        let mut unique = Vec::new();
        let mut uses = Vec::new();
        let mut size = 0;
        for part in &world.landscape {
            if part.object < first || part.triangles.words().is_empty() {
                continue;
            }
            let bounds = world.objects[part.object].bounds;
            let slot = *ids.entry(Arc::as_ptr(&part.triangles)).or_insert_with(|| {
                let i = unique.len();
                size += std::mem::size_of_val(part.triangles.words());
                unique.push((i, bounds.center, part.triangles.clone()));
                i
            });
            uses.push((slot, bounds));
        }
        if size < minimum {
            return Ok(None);
        }
        // Group neighbouring trees so a page rarely straddles distant cells.
        unique.sort_unstable_by(|(_, a, _), (_, b, _)| {
            (a[0] / 256.)
                .floor()
                .total_cmp(&(b[0] / 256.).floor())
                .then_with(|| a[2].total_cmp(&b[2]))
        });
        let mut ranges = vec![0..0; unique.len()];
        let file = Arc::new(Mapping::write(|out| {
            let mut writer = io::BufWriter::with_capacity(PAGE, out);
            let mut offset = 0;
            let mut bytes = Vec::new();
            for (i, _, tree) in &unique {
                bytes.clear();
                bytes.extend(tree.words().iter().flat_map(|w| w.to_ne_bytes()));
                writer.write_all(&bytes)?;
                ranges[*i] = offset..offset + bytes.len();
                offset += bytes.len();
            }
            writer.flush()
        })?);
        let spans = ranges
            .iter()
            .map(|r| r.start / PAGE..r.end.div_ceil(PAGE))
            .collect();
        let mut pages = PagePlan::new(size.div_ceil(PAGE), spans);
        let trees: Vec<_> = ranges
            .into_iter()
            .map(|r| Arc::new(Tree::Mapped(file.clone(), r)))
            .collect();
        let mut distances = vec![f32::INFINITY; trees.len()];
        let (requests, rx) = mpsc::sync_channel::<([f32; 3], bool)>(1);
        let radius = f32::from(cells) * 256.;
        let run = move || {
            for (eye, sweep) in rx {
                distances.fill(f32::INFINITY);
                nearest_uses(&mut distances, &uses, eye, radius);
                let (target, load, release) =
                    pages.update(&distances, radius, sweep, |a, b, warm| {
                        file.advise(a, b, warm)
                    });
                if load + release > 0 || sweep {
                    eprintln!("shadow_stream bytes={size} target={target} prefetch={load} release={release}");
                }
            }
        };
        std::thread::Builder::new()
            .name("terrain shadows".into())
            .spawn(run)?;
        for part in &mut world.landscape {
            if part.object >= first {
                if let Some(&slot) = ids.get(&Arc::as_ptr(&part.triangles)) {
                    part.triangles = trees[slot].clone();
                }
            }
        }
        Ok(Some(ShadowStream {
            requests,
            last: None,
            frames: 0,
        }))
    }
}

#[cfg(all(test, target_os = "linux", target_pointer_width = "64"))]
#[test]
fn distant_casters_reupload_the_same_shadow_words_after_eviction() -> std::io::Result<()> {
    use crate::landscape::{Caster, InstanceTrees};
    let mut world = World::from_scene(genos_scene::Scene::empty(genos_scene::Floor {
        position: genos_math::Vec3::ZERO,
        half_x: 1.,
        half_z: 1.,
        color: [0.; 3],
    }));
    let first = world.objects.len();
    let shape = |words: &[u32]| Arc::new(Tree::Owned(words.into()));
    let shared = shape(&[0x7fc0_0001, 2, 3]);
    for (x, triangles) in [
        (5000., shared.clone()),
        (-5000., shape(&[4, 5])),
        (0., shared),
    ] {
        let object = world.objects.len();
        world.objects.push(crate::Object {
            hidden: false,
            affects_light: false,
            bounds: crate::Bounds {
                center: [x, 0., 0.],
                half: [1.; 3],
            },
            kind: crate::DrawKind::Mesh {
                vertices: Default::default(),
                normals: Default::default(),
                texcoords: Default::default(),
                color: [1.; 3],
                colors: Default::default(),
                pose: crate::identity_pose(),
                emission: [0.; 3],
                surface: None,
            },
        });
        world.landscape.push(Caster {
            object,
            albedo: 0,
            source: 0,
            plant: None,
            branch: None,
            key: 0,
            tree_key: 1,
            roof: Default::default(),
            detail: false,
            triangles,
            roots: Arc::default(),
        });
    }
    let _stream = linux::open(&mut world, first, 10, 1)?.expect("shadow stream");
    let Tree::Mapped(file, _) = &*world.landscape[0].triangles else {
        panic!("resident cache")
    };
    assert!(file.advise(0, file.bytes().len(), false));
    let mut trees = InstanceTrees::default();
    trees.pack_triangles(&world.landscape, 64);
    let upload: Vec<_> = trees
        .triangles
        .iter()
        .flat_map(|tree| tree.words().iter().copied())
        .collect();
    for (i, expected) in [[0x7fc0_0001, 2, 3].as_slice(), &[4, 5], &[0x7fc0_0001, 2, 3]]
        .iter()
        .enumerate()
    {
        let start = trees.roots_at[i] - 64;
        assert_eq!(&upload[start..start + expected.len()], *expected);
    }
    Ok(())
}

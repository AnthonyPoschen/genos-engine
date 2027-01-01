//! The tree stays resident. Leaves address the same sorted triangles in either store.
use super::{Bounds, Index, Obstacles, Triangle, Vec3};
use std::{
    io,
    ops::Range,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    time::Duration,
};

const PAGE: usize = 65_536;
const RECORD: usize = 40;
const COUNT: usize = PAGE / RECORD;

#[derive(Debug)]
struct Region {
    bounds: Bounds,
    touched: AtomicBool,
}

#[derive(Debug)]
pub(super) struct Pages {
    file: genos_load::page_file::Mapping,
    count: usize,
    regions: Vec<Region>,
}

impl Pages {
    fn create(faces: &[Triangle]) -> io::Result<Self> {
        let mut regions = Vec::with_capacity(faces.len().div_ceil(COUNT));
        let file = genos_load::page_file::Mapping::write(|out| {
            let mut buffer = vec![0; PAGE];
            for group in faces.chunks(COUNT) {
                let mut bounds = Bounds::point(group[0].points[0]);
                for (face, record) in group.iter().zip(buffer.as_chunks_mut::<RECORD>().0) {
                    let id = u32::try_from(face.id)
                        .map_err(|_| io::Error::other("collision index too large"))?;
                    record[..4].copy_from_slice(&id.to_ne_bytes());
                    for (p, xyz) in face.points.iter().zip(record[4..].as_chunks_mut::<12>().0) {
                        bounds.include(*p);
                        for (v, b) in [p.x, p.y, p.z].iter().zip(xyz.as_chunks_mut::<4>().0) {
                            b.copy_from_slice(&v.to_ne_bytes());
                        }
                    }
                }
                out.write_all(&buffer)?;
                regions.push(Region {
                    bounds,
                    touched: AtomicBool::new(false),
                });
            }
            Ok(())
        })?;
        Ok(Self {
            file,
            count: faces.len(),
            regions,
        })
    }

    pub(super) fn len(&self) -> usize {
        self.count
    }

    pub(super) fn visit(&self, mut range: Range<usize>, test: &mut impl FnMut(&Triangle)) {
        while range.start < range.end {
            let i = range.start / COUNT;
            let offset = range.start % COUNT;
            let len = (COUNT - offset).min(range.len());
            self.regions[i].touched.store(true, Ordering::Relaxed);
            let start = i * PAGE + offset * RECORD;
            for words in self.file.bytes()[start..start + len * RECORD]
                .as_chunks::<4>()
                .0
                .as_chunks::<10>()
                .0
            {
                let value = |k: usize| f32::from_ne_bytes(words[k]);
                let points = std::array::from_fn(|n| {
                    Vec3::new(value(1 + n * 3), value(2 + n * 3), value(3 + n * 3))
                });
                test(&Triangle {
                    id: usize::try_from(u32::from_ne_bytes(words[0])).unwrap_or(usize::MAX),
                    points,
                });
            }
            range.start += len;
        }
    }
}

struct Plan {
    pages: Arc<Pages>,
    active: Vec<bool>,
    recent: Vec<u8>,
}
impl Plan {
    fn new(index: &Index) -> io::Result<Option<Self>> {
        if index.faces.len() < COUNT * 16 || index.tree.is_empty() {
            return Ok(None);
        }
        let pages = Arc::new(Pages::create(&index.faces)?);
        let n = pages.regions.len();
        Ok(Some(Self {
            pages,
            active: vec![false; n],
            recent: vec![0; n],
        }))
    }

    fn update(&mut self, eye: [f32; 3], radius: f32, initial: bool, age: bool) -> (usize, usize) {
        let mut loaded = 0;
        let mut released = 0;
        for (i, r) in self.pages.regions.iter().enumerate() {
            let b = r.bounds;
            let dx = (b.lo.x - eye[0]).max(eye[0] - b.hi.x).max(0.);
            let dz = (b.lo.z - eye[2]).max(eye[2] - b.hi.z).max(0.);
            let recent = &mut self.recent[i];
            if r.touched.swap(false, Ordering::Relaxed) {
                *recent = 3;
            } else if age {
                *recent = recent.saturating_sub(1);
            }
            let margin = if self.active[i] { 4. } else { 2. };
            let warm = *recent > 0 || dx.hypot(dz) <= radius + margin * f32::from(crate::CELL_M);
            if !initial && warm == self.active[i] {
                continue;
            }
            if self.pages.file.advise(i * PAGE, (i + 1) * PAGE, warm) {
                self.active[i] = warm;
                if warm {
                    loaded += PAGE;
                } else {
                    released += PAGE;
                }
            }
        }
        (loaded, released)
    }
}

#[derive(Debug)]
pub(super) struct Stream(mpsc::SyncSender<[f32; 3]>);

impl Index {
    fn restore(&mut self) {
        if let Some(pages) = self.pages.take() {
            self.faces.reserve_exact(pages.len());
            pages.visit(0..pages.len(), &mut |t| {
                self.faces.push(Triangle {
                    id: t.id,
                    points: t.points,
                });
            });
        }
    }
}

impl Obstacles {
    pub(super) fn stop_streaming(&mut self) {
        self.stream = None;
        self.solid.restore();
        self.patches.index.restore();
    }

    /// Page large solid and surface indices after building the trees. Queries
    /// always see exact triangles, including outside the requested radius.
    pub fn stream_collision(&mut self, eye: [f32; 3], cells: u16) {
        if self.stream.is_some() || cells == 0 {
            return;
        }
        let radius = f32::from(cells) * f32::from(crate::CELL_M);
        let mut plans = Vec::new();
        for index in [&mut self.solid, &mut self.patches.index] {
            match Plan::new(index) {
                Ok(Some(mut plan)) => {
                    let (warm, cold) = plan.update(eye, radius, true, false);
                    eprintln!(
                        "collision_stream triangles={} warm_bytes={warm} cold_bytes={cold}",
                        plan.pages.count
                    );
                    index.pages = Some(Arc::clone(&plan.pages));
                    index.faces = Vec::new();
                    plans.push(plan);
                }
                Ok(None) => {}
                Err(e) => eprintln!("collision streaming unavailable: {e}"),
            }
        }
        if plans.is_empty() {
            return;
        }
        let (tx, rx) = mpsc::sync_channel::<[f32; 3]>(1);
        let result = std::thread::Builder::new()
            .name("collision pages".into())
            .spawn(move || {
                let mut last = eye;
                let mut since = std::time::Instant::now();
                loop {
                    let pos = match rx.recv_timeout(Duration::from_secs(1)) {
                        Ok(p) => p,
                        Err(mpsc::RecvTimeoutError::Timeout) => last,
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    };
                    let age = since.elapsed() >= Duration::from_secs(1);
                    if !age
                        && (pos[0] - last[0]).abs().max((pos[2] - last[2]).abs())
                            < f32::from(crate::CELL_M) / 8.
                    {
                        continue;
                    }
                    if age {
                        since = std::time::Instant::now();
                    }
                    last = pos;
                    let mut loaded = 0;
                    let mut released = 0;
                    for plan in &mut plans {
                        let (read, drop_bytes) = plan.update(pos, radius, false, age);
                        loaded += read;
                        released += drop_bytes;
                    }
                    if loaded + released > 0 {
                        eprintln!("collision_stream prefetch={loaded} release={released}");
                    }
                }
            });
        match result {
            Ok(_) => self.stream = Some(Stream(tx)),
            Err(e) => {
                eprintln!("collision worker unavailable: {e}");
                self.stop_streaming();
            }
        }
    }

    /// Suggest an additional position to the worker without waiting for storage.
    pub fn prefetch_collision(&self, eye: [f32; 3]) {
        if let Some(stream) = &self.stream {
            let _ = stream.0.try_send(eye);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use genos_load::{GltfMesh, GltfScene, MeshInstance, Primitive};
    use genos_math::Mat4;

    #[test]
    fn a_remote_hit_holds_its_page_until_queries_stop() -> io::Result<()> {
        let pages = Arc::new(Pages::create(&[Triangle {
            id: 17,
            points: [Vec3::ZERO; 3],
        }])?);
        let mut plan = Plan {
            pages,
            active: vec![false],
            recent: vec![0],
        };
        let far = [3585., 0., 0.];
        assert_eq!(plan.update(far, 2560., true, false), (0, PAGE));
        assert_eq!(plan.update([3072., 0., 0.], 2560., false, false), (PAGE, 0));
        assert_eq!(plan.update([3584., 0., 0.], 2560., false, false), (0, 0));
        plan.pages.visit(0..1, &mut |t| assert_eq!(t.id, 17));
        for _ in 0..3 {
            assert_eq!(plan.update(far, 2560., false, true), (0, 0));
        }
        assert_eq!(plan.update(far, 2560., false, true), (0, PAGE));
        Ok(())
    }

    #[test]
    fn cold_geometry_preserves_hits_grip_and_damage_through_rebuild() -> Result<(), String> {
        let mesh = |positions| GltfMesh {
            primitives: vec![Primitive {
                positions,
                indices: vec![0, 1, 2, 0, 2, 3],
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut instances = vec![];
        for i in 0..14000u16 {
            let x = f32::from(i) * 4.;
            for (mesh, name) in [
                (
                    0,
                    if i == 10 {
                        "damage.house.gate.timber.solid"
                    } else {
                        "rail.solid"
                    },
                ),
                (1, "road.gravel"),
            ] {
                instances.push(MeshInstance {
                    mesh,
                    node_name: Some(name.into()),
                    skin: None,
                    transform: Mat4::from_translation(Vec3::X * x).cols,
                });
            }
        }
        let mut world = Obstacles::default();
        world.add_model(&GltfScene {
            meshes: vec![
                mesh(vec![
                    [-1., 0., 0.],
                    [1., 0., 0.],
                    [1., 2., 0.],
                    [-1., 2., 0.],
                ]),
                mesh(vec![
                    [-1., 0., -1.],
                    [1., 0., -1.],
                    [1., 0., 1.],
                    [-1., 0., 1.],
                ]),
            ],
            instances,
            ..Default::default()
        })?;
        world.build();
        let from = Vec3::new(40.25, 1., 2.);
        let to = from - Vec3::Z * 4.;
        let hit = |o: &Obstacles| o.trace(from, to, |_| None).stopped_by;
        let id = hit(&world).ok_or("gate missing")?;
        let count = world.triangles();
        world.stream_collision([50000., 0., 0.], 10);
        assert!(world.solid.pages.is_some() && world.patches.index.pages.is_some());
        assert_eq!(world.triangles(), count);
        assert_eq!(hit(&world), Some(id));
        assert_eq!(
            world.surface_at(Vec3::X * 40.),
            Some(super::super::Surface::Gravel)
        );
        assert!(world.walk(from - Vec3::Y, to - from, None, &|_| Some(0.)).1);
        assert!(world.destroy_piece(id, 2));
        world.prefetch_collision([40., 0., 0.]);
        assert!(hit(&world).is_none());
        assert!(!world.walk(from - Vec3::Y, to - from, None, &|_| Some(0.)).1);
        world.build();
        assert_eq!(world.triangles(), count);
        assert!(hit(&world).is_none());
        world.reset_damage();
        assert_eq!(hit(&world), Some(id));
        Ok(())
    }
}

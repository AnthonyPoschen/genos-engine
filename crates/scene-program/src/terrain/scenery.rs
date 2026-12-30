//! Distance residency for rigid terrain draws. The world keeps stable slots,
//! poses and material indices. Only the four parallel corner arrays change.
use super::{Bounds, DrawKind, Object, World};
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::sync::{
    atomic::{AtomicU64, Ordering},
    mpsc,
};
use std::time::Instant;

const CELL: f32 = 256.;
const AHEAD: f32 = 2. * CELL;
const HYSTERESIS: f32 = 2. * CELL;
const PIPELINE: usize = 4;
const FRAME_BYTES: usize = 4 * 1024 * 1024;
const MIN_CORNERS: usize = 1536;

#[derive(Default)]
struct Corners {
    points: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    uv: Vec<[f32; 2]>,
    colors: Vec<[f32; 3]>,
}

impl Corners {
    fn swap(&mut self, kind: &mut DrawKind) {
        let DrawKind::Mesh {
            vertices,
            normals,
            texcoords,
            colors,
            ..
        } = kind
        else {
            unreachable!("terrain draw changed type")
        };
        std::mem::swap(std::sync::Arc::make_mut(vertices), &mut self.points);
        std::mem::swap(std::sync::Arc::make_mut(normals), &mut self.normals);
        std::mem::swap(std::sync::Arc::make_mut(texcoords), &mut self.uv);
        std::mem::swap(std::sync::Arc::make_mut(colors), &mut self.colors);
    }

    fn distant(&self) -> Option<Self> {
        // Weld to a common half-metre grid. A corner moves at most 44 cm.
        let snap = |p: [f32; 3]| p.map(|x| (x * 2.).round() * 0.5);
        let mut out = Self::default();
        for (i, &[a, b, c]) in self.points.as_chunks::<3>().0.iter().enumerate() {
            let tri = [snap(a), snap(b), snap(c)];
            if tri[0] == tri[1] || tri[1] == tri[2] || tri[2] == tri[0] {
                continue;
            }
            out.points.extend(tri);
            let range = 3 * i..3 * i + 3;
            if !self.normals.is_empty() {
                out.normals.extend_from_slice(&self.normals[range.clone()]);
            }
            if !self.uv.is_empty() {
                out.uv.extend_from_slice(&self.uv[range.clone()]);
            }
            if !self.colors.is_empty() {
                out.colors.extend_from_slice(&self.colors[range]);
            }
            if out.points.len() * 2 > self.points.len() {
                return None;
            }
        }
        if out.points.is_empty() {
            return None;
        }
        out.points.shrink_to_fit();
        out.normals.shrink_to_fit();
        out.uv.shrink_to_fit();
        out.colors.shrink_to_fit();
        Some(out)
    }
}

#[derive(Clone, Copy)]
struct Page {
    offset: u64,
    lengths: [usize; 4],
    bytes: usize,
}

impl Page {
    fn write(file: &mut File, data: &Corners, scratch: &mut Vec<u8>) -> io::Result<Self> {
        let offset = file.stream_position()?;
        scratch.clear();
        let arrays = [
            data.points.as_flattened(),
            data.normals.as_flattened(),
            data.uv.as_flattened(),
            data.colors.as_flattened(),
        ];
        for array in arrays {
            scratch.extend(array.iter().flat_map(|v| v.to_ne_bytes()));
        }
        file.write_all(scratch)?;
        Ok(Self {
            offset,
            lengths: arrays.map(<[f32]>::len),
            bytes: scratch.len(),
        })
    }

    fn read(self, file: &mut File, scratch: &mut Vec<u8>) -> io::Result<Corners> {
        file.seek(SeekFrom::Start(self.offset))?;
        scratch.resize(self.bytes, 0);
        file.read_exact(scratch)?;
        let mut floats = scratch.as_chunks::<4>().0;
        fn array<const N: usize>(
            len: usize,
            floats: &mut &[[u8; 4]],
        ) -> io::Result<Vec<[f32; N]>> {
            let words = floats.split_off(..len).ok_or(io::ErrorKind::UnexpectedEof)?;
            let (rows, tail) = words.as_chunks::<N>();
            if !tail.is_empty() {
                return Err(io::ErrorKind::InvalidData.into());
            }
            Ok(rows.iter().map(|row| row.map(f32::from_ne_bytes)).collect())
        }
        let [points, normals, uv, colors] = self.lengths;
        Ok(Corners {
            points: array(points, &mut floats)?,
            normals: array(normals, &mut floats)?,
            uv: array(uv, &mut floats)?,
            colors: array(colors, &mut floats)?,
        })
    }
}

struct Cache {
    file: File,
    path: Option<std::path::PathBuf>,
}
impl Cache {
    fn new() -> io::Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let name = format!(
            "genos-scenery-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let path = std::env::temp_dir().join(name);
        let mut options = OpenOptions::new();
        options.create_new(true).read(true).write(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let file = options.open(&path)?;
        let path = std::fs::remove_file(&path).err().map(|_| path);
        Ok(Self { file, path })
    }
}
impl Drop for Cache {
    fn drop(&mut self) {
        if let Some(path) = self.path.take() {
            let _ = std::fs::remove_file(path);
        }
    }
}

struct Draw {
    slot: usize,
    page: Page,
    standby: Option<Corners>,
    pending: bool,
}
fn distance(bounds: Bounds, eye: [f32; 3]) -> f32 {
    let axis = |i: usize| ((bounds.center[i] - eye[i]).abs() - bounds.half[i]).max(0.);
    axis(0).hypot(axis(2))
}

enum Request {
    Load(usize, Page),
    Retire(Corners),
}

/// One camera update. Byte counts refer to the four full-resolution corner arrays.
#[derive(Clone, Copy, Debug, Default)]
pub struct SceneryStats {
    pub resident_bytes: usize,
    pub loaded_bytes: usize,
    pub evicted_bytes: usize,
    pub queued: usize,
    pub missing_near: usize,
    pub elapsed: std::time::Duration,
}

pub(super) struct Residency {
    pub(super) stats: SceneryStats,
    draws: Vec<Draw>,
    requests: mpsc::Sender<Request>,
    ready: mpsc::Receiver<(usize, io::Result<Corners>)>,
    pending: usize,
    radius: f32,
    last: [f32; 3],
    wanted: Vec<(f32, usize)>,
    retire: Vec<usize>,
    full_bytes: usize,
    saved: usize,
}

impl Residency {
    pub(super) fn open(
        world: &mut World,
        first: usize,
        eye: [f32; 3],
        cells: u16,
    ) -> Result<Self, String> {
        Self::build(world, first, eye, cells).map_err(|e| format!("scenery stream: {e}"))
    }

    fn build(world: &mut World, first: usize, eye: [f32; 3], cells: u16) -> io::Result<Self> {
        let mut cache = Cache::new()?;
        let mut scratch = Vec::new();
        let radius = f32::from(cells) * CELL;
        let mut draws = Vec::new();
        let mut full_bytes = 0;
        let mut saved = 0;
        for index in first..world.objects.len() {
            if !world.can_stream_landscape(index) {
                continue;
            }
            let obj = &mut world.objects[index];
            let DrawKind::Mesh { vertices, pose, .. } = &obj.kind else {
                continue;
            };
            if vertices.len() < MIN_CORNERS || pose[..12] != genos_render::identity_pose()[..12] {
                continue;
            }
            let mut detail = Corners::default();
            detail.swap(&mut obj.kind);
            let Some(mut far) = detail.distant() else {
                detail.swap(&mut obj.kind);
                continue;
            };
            let page = Page::write(&mut cache.file, &detail, &mut scratch)?;
            full_bytes += page.bytes;
            let standby = if distance(obj.bounds, eye) <= radius + AHEAD {
                detail.swap(&mut obj.kind);
                Some(far)
            } else {
                saved += page.bytes;
                far.swap(&mut obj.kind);
                None
            };
            draws.push(Draw {
                slot: index - first,
                page,
                standby,
                pending: false,
            });
        }
        let (requests, rx) = mpsc::channel();
        let (tx, ready) = mpsc::channel();
        std::thread::Builder::new()
            .name("scenery".into())
            .spawn(move || {
                while let Ok(request) = rx.recv() {
                    match request {
                        Request::Load(id, page) => {
                            if tx
                                .send((id, page.read(&mut cache.file, &mut scratch)))
                                .is_err()
                            {
                                break;
                            }
                        }
                        Request::Retire(data) => drop(data),
                    }
                }
            })?;
        eprintln!(
            "scenery cells={cells} draws={} detail_bytes={full_bytes} unloaded_bytes={saved}",
            draws.len()
        );
        Ok(Self {
            stats: SceneryStats {
                resident_bytes: full_bytes - saved,
                ..SceneryStats::default()
            },
            draws,
            requests,
            ready,
            pending: 0,
            radius,
            last: eye,
            wanted: Vec::new(),
            retire: Vec::new(),
            full_bytes,
            saved,
        })
    }

    fn plan(&mut self, eye: [f32; 3], objects: &[Object]) {
        self.wanted.clear();
        self.retire.clear();
        self.last = eye;
        for (id, draw) in self.draws.iter().enumerate() {
            let d = distance(objects[draw.slot].bounds, eye);
            if draw.standby.is_some() {
                if d > self.radius + AHEAD + HYSTERESIS {
                    self.retire.push(id);
                }
            } else if !draw.pending && d <= self.radius + AHEAD {
                self.wanted.push((d, id));
            }
        }
        self.wanted
            .sort_unstable_by(|a, b| b.0.total_cmp(&a.0).then(b.1.cmp(&a.1)));
    }

    pub(super) fn update(&mut self, eye: [f32; 3], objects: &mut [Object]) -> Result<(), String> {
        self.advance(eye, objects, false)
    }

    pub(super) fn prepare(&mut self, eye: [f32; 3], objects: &mut [Object]) -> Result<(), String> {
        self.plan(eye, objects);
        while self.pending > 0 || !self.wanted.is_empty() || !self.retire.is_empty() {
            self.advance(eye, objects, true)?;
        }
        Ok(())
    }

    fn advance(&mut self, eye: [f32; 3], objects: &mut [Object], wait: bool) -> Result<(), String> {
        let started = Instant::now();
        if (self.last[0] - eye[0])
            .abs()
            .max((self.last[2] - eye[2]).abs())
            >= CELL / 8.
        {
            self.plan(eye, objects);
        }
        let mut installed = 0;
        let mut retired = 0;
        let stopped = || "scenery worker stopped".to_owned();
        while self.pending > 0 && installed < FRAME_BYTES {
            let (id, result) = if wait {
                self.ready.recv().map_err(|_| stopped())?
            } else {
                match self.ready.try_recv() {
                    Ok(data) => data,
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => return Err(stopped()),
                }
            };
            self.pending -= 1;
            let draw = &mut self.draws[id];
            draw.pending = false;
            let mut detail = result.map_err(|e| format!("scenery read: {e}"))?;
            let obj = &mut objects[draw.slot];
            if distance(obj.bounds, eye) > self.radius + AHEAD + HYSTERESIS {
                self.requests
                    .send(Request::Retire(detail))
                    .map_err(|_| stopped())?;
                continue;
            }
            installed += draw.page.bytes;
            self.saved -= draw.page.bytes;
            detail.swap(&mut obj.kind);
            draw.standby = Some(detail);
        }
        while self.pending < PIPELINE {
            let Some((_, id)) = self.wanted.pop() else {
                break;
            };
            let draw = &mut self.draws[id];
            self.requests
                .send(Request::Load(id, draw.page))
                .map_err(|_| stopped())?;
            draw.pending = true;
            self.pending += 1;
        }
        while retired < FRAME_BYTES {
            let Some(id) = self.retire.pop() else { break };
            let draw = &mut self.draws[id];
            let mut far = draw.standby.take().ok_or("cannot retire nonresident scenery")?;
            far.swap(&mut objects[draw.slot].kind);
            retired += draw.page.bytes;
            self.saved += draw.page.bytes;
            self.requests
                .send(Request::Retire(far))
                .map_err(|_| stopped())?;
        }
        let queued = self.pending + self.wanted.len();
        let missing_near = if queued == 0 {
            0
        } else {
            self.draws
                .iter()
                .filter(|draw| {
                    draw.standby.is_none()
                        && distance(objects[draw.slot].bounds, eye) <= self.radius
                })
                .count()
        };
        self.stats = SceneryStats {
            resident_bytes: self.full_bytes - self.saved,
            loaded_bytes: installed,
            evicted_bytes: retired,
            queued,
            missing_near,
            elapsed: started.elapsed(),
        };
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crossing_back_restores_every_corner_without_replacing_live_state() -> Result<(), String> {
        let mut world = crate::outdoor_world(None, None, &[]);
        let first = world.objects.len();
        let mut object = super::super::vacant();
        let mut points = vec![[0., 0., 0.], [1., 0., 0.], [0., 0., 1.]];
        for _ in 0..512 {
            points.extend([[0., 0., 0.], [0.02, 0., 0.], [0., 0., 0.03]]);
        }
        let mut source = Corners {
            normals: vec![[0., 1., 0.]; points.len()],
            uv: vec![[0.3, 0.7]; points.len()],
            colors: vec![[0.1, 0.2, 0.3]; points.len()],
            points: points.clone(),
        };
        source.swap(&mut object.kind);
        world.objects.push(object);
        let far = [-4100., 0., 0.];
        let mut stream = Residency::open(&mut world, first, far, 10)?;
        let draws = &mut world.objects[first..];
        let count = |o: &Object| match &o.kind {
            DrawKind::Mesh { vertices, .. } => vertices.len(),
            _ => 0,
        };
        assert_eq!(count(&draws[0]), 3);
        draws[0].hidden = false;
        for _ in 0..2 {
            stream.prepare([-3000., 0., 0.], draws)?;
            let DrawKind::Mesh {
                vertices,
                normals,
                texcoords,
                colors,
                ..
            } = &draws[0].kind
            else {
                return Err("lost mesh".into());
            };
            assert_eq!(vertices.as_ref(), &points);
            assert_eq!(normals.as_ref(), &vec![[0., 1., 0.]; points.len()]);
            assert_eq!(texcoords.as_ref(), &vec![[0.3, 0.7]; points.len()]);
            assert_eq!(colors.as_ref(), &vec![[0.1, 0.2, 0.3]; points.len()]);
            stream.update([-3300., 0., 0.], draws)?;
            assert_eq!(count(&draws[0]), points.len());
            stream.update(far, draws)?;
            assert_eq!(count(&draws[0]), 3);
            assert!(!draws[0].hidden);
        }
        stream.update([0.; 3], draws)?;
        stream.prepare(far, draws)?;
        assert_eq!(count(&draws[0]), 3);
        Ok(())
    }
}

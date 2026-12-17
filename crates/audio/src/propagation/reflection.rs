use super::{AcousticScene, Face, Listener, Paths, Route, Surface, Vec3};

const MAX_FACES: usize = 8;

#[derive(Clone, Copy)]
struct Plane<'a> {
    surface: &'a Surface,
    side: u8,
    normal: Vec3,
    offset: f32,
    weight: f32,
}

impl Plane<'_> {
    fn face(self) -> Face {
        Face {
            surface: self.surface.id,
            side: self.side,
        }
    }

    fn distance(self, point: Vec3) -> f32 {
        self.normal.dot(point) - self.offset
    }

    fn image(self, point: Vec3) -> Vec3 {
        point - self.normal * (2.0 * self.distance(point))
    }

    fn hit(self, image: Vec3, receiver: Vec3) -> Option<Vec3> {
        let near = self.distance(receiver);
        let far = -self.distance(image);
        if near <= 0.0 || far <= 0.0 {
            return None;
        }
        let p = receiver + (image - receiver) * (near / (near + far));
        let p = p - self.normal * self.distance(p);
        let b = self.surface.barrier;
        let inside = |value: f32, a: f32, b: f32| value >= a.min(b) && value <= a.max(b);
        (inside(p.x, b.min.x, b.max.x)
            && inside(p.y, b.min.y, b.max.y)
            && inside(p.z, b.min.z, b.max.z))
        .then_some(p)
    }
}

impl AcousticScene<'_> {
    pub(super) fn reflections(&self, source: Vec3, listener: &Listener, paths: &mut Paths) {
        let receiver = listener.position;
        let mut faces: [Option<Plane<'_>>; MAX_FACES] = [None; MAX_FACES];
        for surface in self.surfaces.iter().filter(|s| s.reflection > 0.0) {
            let b = surface.barrier;
            for (side, normal) in
                (0..6).zip([-Vec3::X, Vec3::X, -Vec3::Y, Vec3::Y, -Vec3::Z, Vec3::Z])
            {
                let offset = normal.dot(b.min).max(normal.dot(b.max));
                let mut plane = Plane {
                    surface,
                    side,
                    normal,
                    offset,
                    weight: 0.0,
                };
                if plane.hit(plane.image(source), receiver).is_none() {
                    continue;
                }
                plane.weight =
                    surface.reflection / (plane.image(source) - receiver).length().max(1.0);
                let mut candidate = Some(plane);
                for slot in &mut faces {
                    let Some(next) = candidate else { break };
                    if slot.is_none_or(|old| old.weight < next.weight) {
                        std::mem::swap(slot, &mut candidate);
                    }
                }
                paths.omitted_faces += usize::from(candidate.is_some());
            }
        }
        for first in faces.iter().flatten() {
            let image = first.image(source);
            if let Some(p) = first.hit(image, receiver) {
                let mut path = self.path(
                    source,
                    &[p],
                    listener,
                    Route::Bounce(first.face()),
                    first.surface.reflection,
                );
                path.filter(first.surface.reflection_hz);
                paths.echo(path);
            }
            for second in faces
                .iter()
                .flatten()
                .filter(|p| p.surface.id != first.surface.id)
            {
                let Some(q) = second.hit(second.image(image), receiver) else {
                    continue;
                };
                let Some(p) = first.hit(image, q) else {
                    continue;
                };
                let route = Route::Double(first.face(), second.face());
                let mut path = self.path(
                    source,
                    &[p, q],
                    listener,
                    route,
                    first.surface.reflection * second.surface.reflection,
                );
                path.filter(first.surface.reflection_hz);
                path.filter(second.surface.reflection_hz);
                paths.echo(path);
            }
        }
    }
}

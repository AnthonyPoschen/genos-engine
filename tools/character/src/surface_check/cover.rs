//! Reuse the posed triangle bounds for all hidden clothing regions.
use super::{center, normal, round, Inspection};
use crate::{geometry::mean, layer_gaps::intersect, Vec3};
use serde_json::{json, Value};
const REACH: f64 = 0.05;
type Triangle = (usize, [Vec3; 3]);
struct Node {
    lo: Vec3,
    hi: Vec3,
    children: Option<Box<[Node; 2]>>,
}
impl Node {
    fn build(tris: &mut [Triangle]) -> Self {
        let mut lo = Vec3::splat(f64::INFINITY);
        let mut hi = -lo;
        for (_, points) in tris.iter() {
            for &p in points {
                lo = lo.min(p);
                hi = hi.max(p);
            }
        }
        let children = if tris.len() > 12 {
            let axis = (hi - lo).max_position();
            let mid = tris.len() / 2;
            let key = |tri: &Triangle| tri.1.iter().map(|p| p[axis]).sum::<f64>();
            tris.select_nth_unstable_by(mid, |a, b| key(a).total_cmp(&key(b)));
            let (left, right) = tris.split_at_mut(mid);
            Some(Box::new([Self::build(left), Self::build(right)]))
        } else {
            None
        };
        Self { lo, hi, children }
    }
    fn hit(&self, tris: &[Triangle], origin: Vec3, dir: Vec3, own: &[bool]) -> bool {
        let (mut near, mut far) = (0_f64, REACH);
        for i in 0..3 {
            if dir[i].abs() < 1e-16 {
                if origin[i] < self.lo[i] || origin[i] > self.hi[i] {
                    return false;
                }
                continue;
            }
            let start = (self.lo[i] - origin[i]) / dir[i];
            let end = (self.hi[i] - origin[i]) / dir[i];
            near = near.max(start.min(end));
            far = far.min(start.max(end));
            if near > far {
                return false;
            }
        }
        if let Some(children) = &self.children {
            let (left, right) = tris.split_at(tris.len() / 2);
            children[0].hit(left, origin, dir, own) || children[1].hit(right, origin, dir, own)
        } else {
            tris.iter().any(|&(face, tri)| {
                !own[face] && intersect(origin, dir, tri).is_some_and(|d| d > 0. && d <= REACH)
            })
        }
    }
}
impl Inspection<'_> {
    pub(super) fn exposed(&self, points: &[Vec3]) -> (usize, Value) {
        let mut triangles = vec![];
        for &i in &self.drawn {
            let face = &self.mesh.faces[i];
            for edge in face[1..].windows(2) {
                triangles.push((i, [points[face[0]], points[edge[0]], points[edge[1]]]));
            }
        }
        let tree = Node::build(&mut triangles);
        let mut total = 0;
        let mut report = json!({});
        for region in &self.regions {
            let mut miss = vec![];
            for &i in &region.hidden {
                let face = &self.mesh.faces[i];
                let origin = center(points, face);
                let dir = normal(points, face).normalize_or_zero();
                if !tree.hit(&triangles, origin, dir, &region.own) {
                    miss.push(origin);
                }
            }
            if !miss.is_empty() {
                report[&region.name] = json!({"faces":miss.len(),"of":region.hidden.len(),"by":region.hiders,"centre":mean(&miss).map(|v|round(v,1000.))});
                total += miss.len();
            }
        }
        (total, report)
    }
}

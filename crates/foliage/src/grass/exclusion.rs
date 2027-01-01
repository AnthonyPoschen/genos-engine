//! Object footprints stay separate from brush history so repainting keeps their clearances.
use super::{zone, Grass};
use genos_json::Value;
use genos_math::f32_from_f64;

type Point = [f32; 2];

#[derive(Debug)]
struct Footprint {
    points: Vec<Point>,
    clearance: f32,
    lo: Point,
    hi: Point,
}

impl Footprint {
    fn read(value: &Value) -> Result<Self, String> {
        let points = zone::parse(value)?;
        zone::bounds(&points)?;
        let clearance = match value.get("clearance") {
            None => 0.,
            Some(n) => f32_from_f64(n.as_f64().ok_or("expected numeric clearance")?),
        };
        if !clearance.is_finite() || clearance < 0. {
            return Err("expected finite nonnegative clearance in metres".into());
        }
        let lo = std::array::from_fn(|i| points.iter().map(|p| p[i]).fold(f32::MAX, f32::min));
        let hi = std::array::from_fn(|i| points.iter().map(|p| p[i]).fold(f32::MIN, f32::max));
        Ok(Self {
            points,
            clearance,
            lo,
            hi,
        })
    }
}

// Split at the median along the longest dimension. Long fences occupy one
// leaf regardless of their length, including when they cross the origin.
#[derive(Debug)]
struct Node {
    lo: Point,
    hi: Point,
    children: Option<Box<[Node; 2]>>,
    items: Vec<Footprint>,
}

impl Node {
    fn build(mut items: Vec<Footprint>) -> Self {
        let lo: Point = std::array::from_fn(|i| {
            items
                .iter()
                .map(|p| p.lo[i] - p.clearance)
                .fold(f32::MAX, f32::min)
        });
        let hi: Point = std::array::from_fn(|i| {
            items
                .iter()
                .map(|p| p.hi[i] + p.clearance)
                .fold(f32::MIN, f32::max)
        });
        let children = if items.len() > 4 {
            let axis = usize::from(hi[1] - lo[1] > hi[0] - lo[0]);
            let mid = items.len() / 2;
            let key = |p: &Footprint| p.lo[axis] + p.hi[axis];
            items.select_nth_unstable_by(mid, |a, b| key(a).total_cmp(&key(b)));
            let right = items.split_off(mid);
            Some(Box::new([
                Self::build(std::mem::take(&mut items)),
                Self::build(right),
            ]))
        } else {
            None
        };
        Self {
            lo,
            hi,
            children,
            items,
        }
    }

    fn blocks(&self, p: Point, radius: f32, woody: bool) -> bool {
        let outside =
            |lo: Point, hi: Point, r: f32| (0..2).any(|i| p[i] < lo[i] - r || p[i] > hi[i] + r);
        if outside(self.lo, self.hi, radius) {
            return false;
        }
        if let Some(pair) = &self.children {
            return pair.iter().any(|child| child.blocks(p, radius, woody));
        }
        self.items.iter().any(|item| {
            let reach = radius + if woody { item.clearance } else { 0. };
            !outside(item.lo, item.hi, reach)
                && (zone::contains(zone::edges(&item.points), p[0], p[1])
                    || zone::distance(zone::edges(&item.points), p[0], p[1]) <= reach)
        })
    }
}

#[derive(Debug)]
pub(super) struct Exclusions {
    pub(super) source: Value,
    root: Node,
}
impl Exclusions {
    pub(super) fn read(doc: &Value) -> Result<Option<std::sync::Arc<Self>>, String> {
        let Some(source) = doc.get("exclusions") else {
            return Ok(None);
        };
        let items = source
            .as_array()
            .ok_or("expected exclusions array")?
            .iter()
            .enumerate()
            .map(|(i, v)| Footprint::read(v).map_err(|e| format!("exclusion {i}: {e}")))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Some(std::sync::Arc::new(Self {
            source: source.clone(),
            root: Node::build(items),
        })))
    }

    pub(super) fn blocks(&self, p: Point, radius: f32, woody: bool) -> bool {
        self.root
            .blocks(p, radius + p[0].abs().max(p[1].abs()) * f32::EPSILON, woody)
    }
}

impl Grass {
    /// Object polygons preserved with this field's ground paint.
    #[must_use]
    pub fn exclusion_count(&self) -> usize {
        self.exclusions
            .as_ref()
            .and_then(|e| e.source.as_array())
            .map_or(0, <[Value]>::len)
    }
}

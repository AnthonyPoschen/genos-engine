//! A* on the polygon graph, then a funnel inside the corridor it chose.
//!
//! Costs are `ceil` of the 3D millimetre length between centroids. The
//! heuristic is `floor` of the same length, so it does not overestimate a sum
//! of ceils. The tie-break is lower `f`, then lower `g`, then lower node id.
//! Neighbour ids are already sorted. The scratch vectors stay with the
//! planner: a second query reuses them after [`AStarFunnel::recycle`].

use std::cmp::Ordering;
use std::collections::BinaryHeap;

use crate::mesh::NavMesh;
use crate::tile::{Millimetre, Vertex};

/// Which graph a planner is allowed to search.
pub enum NavGraph<'a> {
    /// Polygon graph, including border portals.
    Ground(&'a NavMesh),
    /// Sparse volume graph. No planner in this stage walks it.
    Volume(&'a VolumeGraph),
}

/// Present so a volume query type-checks. Stage N14 fills it in.
pub struct VolumeGraph;

/// What the caller asked for. Coordinates are millimetres.
pub struct Query {
    /// Start X.
    pub start_x: Millimetre,
    /// Start Y.
    pub start_y: Millimetre,
    /// Start Z.
    pub start_z: Millimetre,
    /// Goal X.
    pub goal_x: Millimetre,
    /// Goal Y.
    pub goal_y: Millimetre,
    /// Goal Z.
    pub goal_z: Millimetre,
}

/// Nodes this call may pop. The planner decrements `expansions_left`.
pub struct Budget {
    /// Remaining pops. Zero means this call returns [`SearchStep::Running`].
    pub expansions_left: u32,
}

/// One step of a search that may resume.
pub enum SearchStep {
    /// The open set is still live. Call `search` again with the same query.
    Running,
    /// A corridor. The funnel points are taut inside it.
    Found(Corridor),
    /// Start and goal are on the mesh and no path connects them, or a point
    /// missed every polygon.
    None,
    /// This planner has no successor function on this graph.
    Unsupported,
}

/// Polygon sequence plus the taut points. Neither list is empty.
pub struct Corridor {
    nodes: Vec<u32>,
    points: Vec<Vertex>,
}

impl Corridor {
    /// Node ids from the start polygon to the goal polygon.
    #[must_use]
    pub fn nodes(&self) -> &[u32] {
        &self.nodes
    }

    /// Funnel points, start through goal.
    #[must_use]
    pub fn points(&self) -> &[Vertex] {
        &self.points
    }

    pub(crate) fn into_parts(self) -> (Vec<u32>, Vec<Vertex>) {
        (self.nodes, self.points)
    }
}

/// Planner ids from ADR 0043. Only [`PlannerId::AStarFunnel`] runs in this stage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlannerId {
    /// A* plus a funnel. The default.
    AStarFunnel,
    /// Any-angle search. Later stage.
    Polyanya,
    /// Cluster search. Later stage.
    Hierarchical,
    /// Shared goal field. Later stage.
    FlowField,
    /// Replan with D* Lite. Later stage.
    DLite,
    /// Replan with LPA*. Later stage.
    LpaStar,
    /// Volume A*. Later stage.
    GraphAstar,
    /// Refused until the ADR's five conditions hold.
    Learned,
}

/// The planner contract. `search` may return [`SearchStep::Running`].
pub trait Planner {
    /// Which id this value is.
    fn id(&self) -> PlannerId;

    /// One budget slice.
    fn search(&mut self, graph: NavGraph<'_>, query: &Query, budget: &mut Budget) -> SearchStep;
}

/// A* with a funnel. The scratch lives here.
pub struct AStarFunnel {
    heap: BinaryHeap<Open>,
    g: Vec<u32>,
    parent: Vec<u32>,
    stamp: Vec<u32>,
    epoch: u32,
    chain: Vec<u32>,
    portals: Vec<Portal>,
    points: Vec<Vertex>,
    spare_chain: Vec<u32>,
    spare_points: Vec<Vertex>,
    live: Option<Live>,
    unsupported: u64,
    grew: bool,
}

#[derive(Clone, Copy, Eq, PartialEq)]
struct Open {
    f: u32,
    g: u32,
    id: u32,
}

impl Ord for Open {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .f
            .cmp(&self.f)
            .then(other.g.cmp(&self.g))
            .then(other.id.cmp(&self.id))
    }
}

impl PartialOrd for Open {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

struct Live {
    generation: u32,
    start: u32,
    goal: u32,
    start_at: Vertex,
    goal_at: Vertex,
}

#[derive(Clone, Copy)]
struct Portal {
    left_x: i32,
    left_y: i32,
    left_z: i32,
    right_x: i32,
    right_y: i32,
    right_z: i32,
}

impl Default for AStarFunnel {
    fn default() -> Self {
        Self::new()
    }
}

impl AStarFunnel {
    /// Empty scratch.
    #[must_use]
    pub fn new() -> Self {
        Self {
            heap: BinaryHeap::new(),
            g: Vec::new(),
            parent: Vec::new(),
            stamp: Vec::new(),
            epoch: 0,
            chain: Vec::new(),
            portals: Vec::new(),
            points: Vec::new(),
            spare_chain: Vec::new(),
            spare_points: Vec::new(),
            live: None,
            unsupported: 0,
            grew: false,
        }
    }

    /// `nav.planner_unsupported`.
    #[must_use]
    pub const fn unsupported(&self) -> u64 {
        self.unsupported
    }

    /// True when the last `search` grew a scratch buffer.
    #[must_use]
    pub const fn scratch_grew(&self) -> bool {
        self.grew
    }

    /// Put a corridor's buffers back so the next query can reuse them.
    pub fn recycle(&mut self, step: SearchStep) {
        if let SearchStep::Found(corridor) = step {
            let (nodes, points) = corridor.into_parts();
            self.spare_chain = nodes;
            self.spare_points = points;
        }
    }
}

impl Planner for AStarFunnel {
    fn id(&self) -> PlannerId {
        PlannerId::AStarFunnel
    }

    fn search(&mut self, graph: NavGraph<'_>, query: &Query, budget: &mut Budget) -> SearchStep {
        self.grew = false;
        let NavGraph::Ground(mesh) = graph else {
            self.unsupported += 1;
            self.live = None;
            return SearchStep::Unsupported;
        };
        let start_at = point(query.start_x, query.start_y, query.start_z);
        let goal_at = point(query.goal_x, query.goal_y, query.goal_z);
        let Some(start) = mesh.locate(query.start_x, query.start_y, query.start_z) else {
            self.live = None;
            return SearchStep::None;
        };
        let Some(goal) = mesh.locate(query.goal_x, query.goal_y, query.goal_z) else {
            self.live = None;
            return SearchStep::None;
        };
        let same = self.live.as_ref().is_some_and(|live| {
            live.generation == mesh.generation()
                && live.start == start
                && live.goal == goal
                && live.start_at == start_at
                && live.goal_at == goal_at
        });
        if !same {
            self.begin(mesh, start, goal, start_at, goal_at);
        }
        self.expand(mesh, budget)
    }
}

impl AStarFunnel {
    fn begin(&mut self, mesh: &NavMesh, start: u32, goal: u32, start_at: Vertex, goal_at: Vertex) {
        self.epoch = self.epoch.wrapping_add(1);
        if self.epoch == 0 {
            self.stamp.fill(0);
            self.epoch = 1;
        }
        let count = usize::try_from(mesh.node_count()).unwrap_or(0);
        self.ensure(count);
        self.heap.clear();
        let heuristic = heuristic_mm(
            mesh.centroid(start).unwrap_or(start_at),
            mesh.centroid(goal).unwrap_or(goal_at),
        );
        self.set_g(start, 0);
        self.set_parent(start, start);
        self.push_open(Open {
            f: heuristic,
            g: 0,
            id: start,
        });
        self.live = Some(Live {
            generation: mesh.generation(),
            start,
            goal,
            start_at,
            goal_at,
        });
    }

    fn expand(&mut self, mesh: &NavMesh, budget: &mut Budget) -> SearchStep {
        let Some(live) = self.live.as_ref() else {
            return SearchStep::None;
        };
        let start = live.start;
        let goal = live.goal;
        let start_at = live.start_at;
        let goal_at = live.goal_at;
        let goal_centroid = mesh.centroid(goal).unwrap_or(goal_at);
        loop {
            if budget.expansions_left == 0 {
                return SearchStep::Running;
            }
            let Some(open) = self.heap.pop() else {
                self.live = None;
                return SearchStep::None;
            };
            if self.g_of(open.id) != open.g {
                continue;
            }
            budget.expansions_left -= 1;
            if open.id == goal {
                return self.finish(mesh, start, goal, start_at, goal_at);
            }
            let node_g = open.g;
            let node_at = mesh.centroid(open.id).unwrap_or(start_at);
            for &next in mesh.neighbours(open.id) {
                let Some(next_at) = mesh.centroid(next) else {
                    continue;
                };
                let step = edge_cost_mm(node_at, next_at);
                let next_g = node_g.saturating_add(step);
                if next_g >= self.g_of(next) {
                    continue;
                }
                self.set_g(next, next_g);
                self.set_parent(next, open.id);
                let f = next_g.saturating_add(heuristic_mm(next_at, goal_centroid));
                self.push_open(Open {
                    f,
                    g: next_g,
                    id: next,
                });
            }
        }
    }

    fn finish(
        &mut self,
        mesh: &NavMesh,
        start: u32,
        goal: u32,
        start_at: Vertex,
        goal_at: Vertex,
    ) -> SearchStep {
        self.live = None;
        if self.chain.capacity() < self.spare_chain.capacity() {
            self.chain = std::mem::take(&mut self.spare_chain);
        }
        self.chain.clear();
        let mut cursor = goal;
        self.chain.push(cursor);
        let mut guard = 0u32;
        while cursor != start && guard < mesh.node_count() {
            cursor = self.parent_of(cursor);
            self.chain.push(cursor);
            guard += 1;
        }
        if self.chain.last().copied() != Some(start) {
            return SearchStep::None;
        }
        self.chain.reverse();
        self.pull(mesh, start_at, goal_at);
        if self.points.is_empty() || self.chain.is_empty() {
            return SearchStep::None;
        }
        let nodes = std::mem::replace(&mut self.chain, std::mem::take(&mut self.spare_chain));
        let points = std::mem::replace(&mut self.points, std::mem::take(&mut self.spare_points));
        SearchStep::Found(Corridor { nodes, points })
    }

    fn pull(&mut self, mesh: &NavMesh, start_at: Vertex, goal_at: Vertex) {
        if self.points.capacity() < self.spare_points.capacity() {
            self.points = std::mem::take(&mut self.spare_points);
        }
        self.portals.clear();
        self.push_portal(Portal {
            left_x: start_at.x.get(),
            left_y: start_at.y.get(),
            left_z: start_at.z.get(),
            right_x: start_at.x.get(),
            right_y: start_at.y.get(),
            right_z: start_at.z.get(),
        });
        let hops = self.chain.len();
        for index in 0..hops.saturating_sub(1) {
            let from = self.chain[index];
            let to = self.chain[index + 1];
            let Some((left, right)) = mesh.crossing(from, to) else {
                continue;
            };
            self.push_portal(Portal {
                left_x: left.x.get(),
                left_y: left.y.get(),
                left_z: left.z.get(),
                right_x: right.x.get(),
                right_y: right.y.get(),
                right_z: right.z.get(),
            });
        }
        self.push_portal(Portal {
            left_x: goal_at.x.get(),
            left_y: goal_at.y.get(),
            left_z: goal_at.z.get(),
            right_x: goal_at.x.get(),
            right_y: goal_at.y.get(),
            right_z: goal_at.z.get(),
        });
        let before = self.points.capacity();
        funnel(&self.portals, start_at, goal_at, &mut self.points);
        if self.points.capacity() > before {
            self.grew = true;
        }
    }

    fn ensure(&mut self, count: usize) {
        if self.g.capacity() < count
            || self.parent.capacity() < count
            || self.stamp.capacity() < count
        {
            self.grew = true;
        }
        if self.g.len() < count {
            self.g.resize(count, 0);
        }
        if self.parent.len() < count {
            self.parent.resize(count, 0);
        }
        if self.stamp.len() < count {
            self.stamp.resize(count, 0);
        }
    }

    fn push_open(&mut self, item: Open) {
        let before = self.heap.capacity();
        self.heap.push(item);
        if self.heap.capacity() > before {
            self.grew = true;
        }
    }

    fn push_portal(&mut self, portal: Portal) {
        let before = self.portals.capacity();
        self.portals.push(portal);
        if self.portals.capacity() > before {
            self.grew = true;
        }
    }

    fn g_of(&self, id: u32) -> u32 {
        let Some(index) = usize::try_from(id).ok() else {
            return u32::MAX;
        };
        if self.stamp.get(index).copied() == Some(self.epoch) {
            self.g.get(index).copied().unwrap_or(u32::MAX)
        } else {
            u32::MAX
        }
    }

    fn set_g(&mut self, id: u32, value: u32) {
        let Some(index) = usize::try_from(id).ok() else {
            return;
        };
        if let Some(slot) = self.g.get_mut(index) {
            *slot = value;
        }
        if let Some(slot) = self.stamp.get_mut(index) {
            *slot = self.epoch;
        }
    }

    fn set_parent(&mut self, id: u32, parent: u32) {
        if let Some(slot) = usize::try_from(id)
            .ok()
            .and_then(|index| self.parent.get_mut(index))
        {
            *slot = parent;
        }
    }

    fn parent_of(&self, id: u32) -> u32 {
        usize::try_from(id)
            .ok()
            .and_then(|index| self.parent.get(index))
            .copied()
            .unwrap_or(id)
    }
}

fn point(x: Millimetre, y: Millimetre, z: Millimetre) -> Vertex {
    Vertex { x, y, z }
}

/// `ceil` of the Euclidean length, in millimetres.
#[must_use]
pub fn edge_cost_mm(from: Vertex, to: Vertex) -> u32 {
    let square = length_sq(from, to);
    let floor = isqrt(square);
    if floor.saturating_mul(floor) == square {
        u32::try_from(floor).unwrap_or(u32::MAX)
    } else {
        u32::try_from(floor.saturating_add(1)).unwrap_or(u32::MAX)
    }
}

/// `floor` of the Euclidean length. Admissible against [`edge_cost_mm`].
#[must_use]
pub fn heuristic_mm(from: Vertex, to: Vertex) -> u32 {
    u32::try_from(isqrt(length_sq(from, to))).unwrap_or(u32::MAX)
}

fn length_sq(from: Vertex, to: Vertex) -> u64 {
    let dx = i64::from(from.x.get()).abs_diff(i64::from(to.x.get()));
    let dy = i64::from(from.y.get()).abs_diff(i64::from(to.y.get()));
    let dz = i64::from(from.z.get()).abs_diff(i64::from(to.z.get()));
    dx.saturating_mul(dx)
        .saturating_add(dy.saturating_mul(dy))
        .saturating_add(dz.saturating_mul(dz))
}

fn isqrt(value: u64) -> u64 {
    if value == 0 {
        return 0;
    }
    let shift = (64 - value.leading_zeros()) / 2 + 1;
    let mut guess = 1u64 << shift.min(63);
    loop {
        let next = u64::midpoint(guess, value / guess);
        if next >= guess {
            return guess;
        }
        guess = next;
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "the funnel restart stays in one loop so the apex and both sides move together"
)]
fn funnel(portals: &[Portal], start_at: Vertex, goal_at: Vertex, out: &mut Vec<Vertex>) {
    out.clear();
    if portals.is_empty() {
        return;
    }
    let mut apex_x = portals[0].left_x;
    let mut apex_y = portals[0].left_y;
    let mut apex_z = portals[0].left_z;
    let mut left_x = apex_x;
    let mut left_y = apex_y;
    let mut left_z = apex_z;
    let mut right_x = apex_x;
    let mut right_y = apex_y;
    let mut right_z = apex_z;
    let mut left_i = 0usize;
    let mut right_i = 0usize;
    out.push(start_at);
    let mut index = 1usize;
    let mut guard = 0usize;
    let limit = portals
        .len()
        .saturating_mul(portals.len())
        .saturating_add(1);
    while index < portals.len() && guard < limit {
        guard += 1;
        let portal = portals[index];
        if side(
            apex_x,
            apex_z,
            right_x,
            right_z,
            portal.right_x,
            portal.right_z,
        ) <= 0
        {
            let apex_is_right = apex_x == right_x && apex_z == right_z;
            if apex_is_right
                || side(
                    apex_x,
                    apex_z,
                    left_x,
                    left_z,
                    portal.right_x,
                    portal.right_z,
                ) > 0
            {
                right_x = portal.right_x;
                right_y = portal.right_y;
                right_z = portal.right_z;
                right_i = index;
            } else {
                out.push(point(
                    Millimetre::new(left_x),
                    Millimetre::new(left_y),
                    Millimetre::new(left_z),
                ));
                apex_x = left_x;
                apex_y = left_y;
                apex_z = left_z;
                right_x = apex_x;
                right_y = apex_y;
                right_z = apex_z;
                left_x = apex_x;
                left_y = apex_y;
                left_z = apex_z;
                right_i = left_i;
                index = left_i + 1;
                left_i = right_i;
                continue;
            }
        }
        if side(apex_x, apex_z, left_x, left_z, portal.left_x, portal.left_z) >= 0 {
            let apex_is_left = apex_x == left_x && apex_z == left_z;
            if apex_is_left
                || side(
                    apex_x,
                    apex_z,
                    right_x,
                    right_z,
                    portal.left_x,
                    portal.left_z,
                ) < 0
            {
                left_x = portal.left_x;
                left_y = portal.left_y;
                left_z = portal.left_z;
                left_i = index;
            } else {
                out.push(point(
                    Millimetre::new(right_x),
                    Millimetre::new(right_y),
                    Millimetre::new(right_z),
                ));
                apex_x = right_x;
                apex_y = right_y;
                apex_z = right_z;
                left_x = apex_x;
                left_y = apex_y;
                left_z = apex_z;
                right_x = apex_x;
                right_y = apex_y;
                right_z = apex_z;
                left_i = right_i;
                index = right_i + 1;
                right_i = left_i;
                continue;
            }
        }
        index += 1;
    }
    let missing_goal = out
        .last()
        .is_none_or(|last| last.x != goal_at.x || last.z != goal_at.z);
    if missing_goal {
        out.push(goal_at);
    }
}

/// Positive when `(cx, cz)` is left of the directed segment.
fn side(ax: i32, az: i32, bx: i32, bz: i32, cx: i32, cz: i32) -> i64 {
    let bx = i64::from(bx) - i64::from(ax);
    let bz = i64::from(bz) - i64::from(az);
    let cx = i64::from(cx) - i64::from(ax);
    let cz = i64::from(cz) - i64::from(az);
    bx * cz - cx * bz
}

#[cfg(test)]
mod tests {
    use super::{funnel, Portal};
    use crate::tile::{Millimetre, Vertex};

    fn at(x: i32, y: i32, z: i32) -> Vertex {
        Vertex {
            x: Millimetre::new(x),
            y: Millimetre::new(y),
            z: Millimetre::new(z),
        }
    }

    fn portal(left: Vertex, right: Vertex) -> Portal {
        Portal {
            left_x: left.x.get(),
            left_y: left.y.get(),
            left_z: left.z.get(),
            right_x: right.x.get(),
            right_y: right.y.get(),
            right_z: right.z.get(),
        }
    }

    #[test]
    fn a_funnel_corner_keeps_the_portal_vertex_height() {
        let start = at(0, 100, 0);
        let goal = at(0, 100, 4_000);
        let raised = at(-1_000, 800, 1_000);
        let portals = [
            portal(start, start),
            portal(raised, at(1_000, 800, 1_000)),
            portal(at(2_000, 900, 500), at(2_000, 900, 500)),
            portal(goal, goal),
        ];
        let mut points = Vec::new();
        funnel(&portals, start, goal, &mut points);
        let corner = points
            .iter()
            .find(|point| point.x.get() == -1_000)
            .unwrap();
        assert_eq!(corner.y.get(), 800);
        assert_eq!(corner.z.get(), 1_000);
        assert_eq!(points[0].y.get(), 100);
        assert_eq!(points.last().unwrap().y.get(), 100);
    }
}

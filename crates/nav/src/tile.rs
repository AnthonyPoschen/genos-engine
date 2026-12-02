//! Published tile. Vertices are millimetres. A polygon has three to six
//! vertices, so an empty or open ring cannot be stored.

use std::fmt;

/// An integer millimetre. The published mesh has no `f32` vertex.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Millimetre(i32);

impl Millimetre {
    /// A coordinate in millimetres.
    #[must_use]
    pub const fn new(value: i32) -> Self {
        Self(value)
    }

    /// The millimetre value.
    #[must_use]
    pub const fn get(self) -> i32 {
        self.0
    }
}

impl fmt::Display for Millimetre {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} mm", self.0)
    }
}

/// A solid box. `max` is exclusive, so a slab from 0 to one voxel is
/// `max_y = 200` when the cell height is 200 mm.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SolidBox {
    min_x: Millimetre,
    min_y: Millimetre,
    min_z: Millimetre,
    max_x: Millimetre,
    max_y: Millimetre,
    max_z: Millimetre,
}

/// A box whose minimum is not strictly below its maximum.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EmptyBox;

impl SolidBox {
    /// A box with positive extent on every axis.
    ///
    /// # Errors
    ///
    /// `EmptyBox` when any axis has `min >= max`.
    pub const fn try_new(
        min_x: i32,
        min_y: i32,
        min_z: i32,
        max_x: i32,
        max_y: i32,
        max_z: i32,
    ) -> Result<Self, EmptyBox> {
        if min_x >= max_x || min_y >= max_y || min_z >= max_z {
            return Err(EmptyBox);
        }
        Ok(Self {
            min_x: Millimetre(min_x),
            min_y: Millimetre(min_y),
            min_z: Millimetre(min_z),
            max_x: Millimetre(max_x),
            max_y: Millimetre(max_y),
            max_z: Millimetre(max_z),
        })
    }

    #[must_use]
    pub const fn min_x(self) -> Millimetre {
        self.min_x
    }
    #[must_use]
    pub const fn min_y(self) -> Millimetre {
        self.min_y
    }
    #[must_use]
    pub const fn min_z(self) -> Millimetre {
        self.min_z
    }
    #[must_use]
    pub const fn max_x(self) -> Millimetre {
        self.max_x
    }
    #[must_use]
    pub const fn max_y(self) -> Millimetre {
        self.max_y
    }
    #[must_use]
    pub const fn max_z(self) -> Millimetre {
        self.max_z
    }
}

/// Id of the compact span that opened a region. Null is not a region.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RegionId(u32);

impl RegionId {
    pub(crate) const fn from_span(span_1based: u32) -> Option<Self> {
        if span_1based == 0 {
            None
        } else {
            Some(Self(span_1based))
        }
    }

    /// The 1-based compact-span index.
    #[must_use]
    pub const fn span(self) -> u32 {
        self.0
    }
}

/// Index into [`NavTile::vertices`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VertexId(u16);

impl VertexId {
    #[must_use]
    pub const fn get(self) -> u16 {
        self.0
    }

    pub(crate) const fn new(value: u16) -> Self {
        Self(value)
    }
}

/// Index into [`NavTile::polygons`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PolygonId(u16);

impl PolygonId {
    #[must_use]
    pub const fn get(self) -> u16 {
        self.0
    }

    pub(crate) const fn new(value: u16) -> Self {
        Self(value)
    }
}

/// One published vertex.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Vertex {
    /// World X.
    pub x: Millimetre,
    /// World Y.
    pub y: Millimetre,
    /// World Z.
    pub z: Millimetre,
}

/// A convex polygon of three to six vertices.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Polygon {
    region: RegionId,
    verts: [VertexId; 6],
    vert_count: u8,
    neighbours: [Option<PolygonId>; 6],
    /// Walkable area id. N1 has one area.
    area: u16,
    flags: u16,
}

impl Polygon {
    pub(crate) fn new(region: RegionId, verts: &[VertexId]) -> Option<Self> {
        let count = verts.len();
        if !(3..=6).contains(&count) {
            return None;
        }
        let mut stored = [VertexId(0); 6];
        for (slot, id) in stored.iter_mut().zip(verts.iter()) {
            *slot = *id;
        }
        let count_u8 = u8::try_from(count).ok()?;
        Some(Self {
            region,
            verts: stored,
            vert_count: count_u8,
            neighbours: [None; 6],
            area: 1,
            flags: 0,
        })
    }

    pub(crate) fn set_neighbour(&mut self, edge: usize, neighbour: PolygonId) {
        if let Some(slot) = self.neighbours.get_mut(edge) {
            *slot = Some(neighbour);
        }
    }

    /// Region that owned the contour.
    #[must_use]
    pub const fn region(self) -> RegionId {
        self.region
    }

    /// Vertices in winding order.
    #[must_use]
    pub fn vertices(&self) -> &[VertexId] {
        let count = usize::from(self.vert_count);
        &self.verts[..count]
    }

    /// Neighbour across each edge, in the same order as [`Self::vertices`].
    /// `None` is an outer edge.
    #[must_use]
    pub fn neighbours(&self) -> &[Option<PolygonId>] {
        let count = usize::from(self.vert_count);
        &self.neighbours[..count]
    }

    /// Area id. Walkable is 1.
    #[must_use]
    pub const fn area(self) -> u16 {
        self.area
    }

    /// Flags. N1 leaves this at 0. A door flag is a later stage.
    #[must_use]
    pub const fn flags(self) -> u16 {
        self.flags
    }
}

/// One published tile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NavTile {
    vertices: Vec<Vertex>,
    polygons: Vec<Polygon>,
}

impl NavTile {
    pub(crate) fn from_parts(vertices: Vec<Vertex>, polygons: Vec<Polygon>) -> Self {
        Self { vertices, polygons }
    }

    /// Vertices in the order polygons refer to.
    #[must_use]
    pub fn vertices(&self) -> &[Vertex] {
        &self.vertices
    }

    /// Polygons in `(min x, min z, region id)` order.
    #[must_use]
    pub fn polygons(&self) -> &[Polygon] {
        &self.polygons
    }

    /// Little-endian millimetre bytes. For each polygon, each vertex, `x`, `y`,
    /// and `z` as `i32`. This is the golden-hash input.
    #[must_use]
    pub fn millimetre_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.polygons.len() * 6 * 12);
        for polygon in &self.polygons {
            for id in polygon.vertices() {
                let vertex = self.vertices[usize::from(id.get())];
                out.extend_from_slice(&vertex.x.get().to_le_bytes());
                out.extend_from_slice(&vertex.y.get().to_le_bytes());
                out.extend_from_slice(&vertex.z.get().to_le_bytes());
            }
        }
        out
    }

    /// Full tile bits, including region ids and neighbour indices.
    /// A missing neighbour is `0xffff`.
    #[must_use]
    pub fn bits(&self) -> Vec<u8> {
        let count = u16::try_from(self.polygons.len()).unwrap_or(u16::MAX);
        let mut out = Vec::new();
        out.extend_from_slice(&count.to_le_bytes());
        for polygon in &self.polygons {
            out.push(polygon.vert_count);
            out.extend_from_slice(&polygon.region.span().to_le_bytes());
            out.extend_from_slice(&polygon.area.to_le_bytes());
            out.extend_from_slice(&polygon.flags.to_le_bytes());
            for id in polygon.vertices() {
                let vertex = self.vertices[usize::from(id.get())];
                out.extend_from_slice(&vertex.x.get().to_le_bytes());
                out.extend_from_slice(&vertex.y.get().to_le_bytes());
                out.extend_from_slice(&vertex.z.get().to_le_bytes());
            }
            for neighbour in polygon.neighbours() {
                let encoded = neighbour.map_or(0xffff, PolygonId::get);
                out.extend_from_slice(&encoded.to_le_bytes());
            }
        }
        out
    }

    /// FNV-1a 64 of [`Self::millimetre_bytes`].
    #[must_use]
    pub fn hash(&self) -> u64 {
        fnv1a64(&self.millimetre_bytes())
    }
}

/// FNV-1a 64, offset basis `0xcbf29ce484222325`.
#[must_use]
pub fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

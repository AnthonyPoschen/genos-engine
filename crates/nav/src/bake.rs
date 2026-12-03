//! Bake one tile into the slot. A failed bake leaves the published tile in place.

use crate::contour::build_contours;
use crate::heightfield::{build_field, tile_origin, FieldError};
use crate::polymesh::{build_mesh, MeshError};
use crate::profile::AgentProfile;
use crate::region::partition;
use crate::tile::{Millimetre, NavTile, SolidBox};

/// What the bake reads. Boxes are world millimetres. `max` on a box is exclusive.
#[derive(Clone, Copy)]
pub struct BakeInput<'a> {
    /// Radius, height, step, and slope.
    pub profile: AgentProfile,
    /// Tile column. The world origin X is `tile_x * 32 m`.
    pub tile_x: i32,
    /// Tile row. The world origin Z is `tile_z * 32 m`.
    pub tile_z: i32,
    /// World Y of voxel 0.
    pub origin_y: Millimetre,
    /// Solid boxes. Order does not change the tile.
    pub boxes: &'a [SolidBox],
}

/// Why a bake did not publish a new tile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BakeError {
    /// The tile index overflowed a millimetre coordinate.
    Tile,
    /// A solid did not fit in the voxel height range.
    Height,
    /// The contour did not become a convex polygon mesh.
    Partition,
    /// The mesh would have more than 256 polygons. `nav.poly_cap` increments.
    PolyCap,
}

/// The published tile for one profile and one tile index, plus the probes N1 owns.
#[derive(Debug)]
pub struct TileSlot {
    tile: Option<NavTile>,
    poly_cap: u64,
    source_was_simplified: u64,
}

impl Default for TileSlot {
    fn default() -> Self {
        Self::new()
    }
}

impl TileSlot {
    /// An empty slot. Nothing is published.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            tile: None,
            poly_cap: 0,
            source_was_simplified: 0,
        }
    }

    /// Bake `input` and publish it when the mesh fits.
    ///
    /// # Errors
    ///
    /// [`BakeError::PolyCap`] increments [`Self::poly_cap`] and keeps the previous
    /// tile. The other errors also keep the previous tile.
    pub fn bake(&mut self, input: &BakeInput<'_>) -> Result<(), BakeError> {
        match build_tile(input) {
            Ok(tile) => {
                self.tile = Some(tile);
                Ok(())
            }
            Err(BakeError::PolyCap) => {
                self.poly_cap += 1;
                Err(BakeError::PolyCap)
            }
            Err(err) => Err(err),
        }
    }

    /// The published tile, when a bake has succeeded.
    #[must_use]
    pub fn tile(&self) -> Option<&NavTile> {
        self.tile.as_ref()
    }

    /// `nav.poly_cap`. Times a bake exceeded 256 polygons.
    #[must_use]
    pub const fn poly_cap(&self) -> u64 {
        self.poly_cap
    }

    /// `nav.source_was_simplified`. N1's input is the boxes themselves, so this
    /// stays 0. The reduced-hull fallback is a later stage.
    #[must_use]
    pub const fn source_was_simplified(&self) -> u64 {
        self.source_was_simplified
    }

    /// `nav.tile_hash` of the published tile.
    #[must_use]
    pub fn tile_hash(&self) -> Option<u64> {
        self.tile.as_ref().map(NavTile::hash)
    }
}

pub(crate) fn build_tile(input: &BakeInput<'_>) -> Result<NavTile, BakeError> {
    let (origin_x, origin_z) = tile_origin(input.tile_x, input.tile_z).ok_or(BakeError::Tile)?;
    let mut field = build_field(
        input.profile,
        origin_x,
        input.origin_y.get(),
        origin_z,
        input.boxes,
    )
    .map_err(map_field)?;
    partition(&mut field);
    let contours = build_contours(&field).map_err(|()| BakeError::Partition)?;
    build_mesh(
        &contours,
        field.origin_x,
        input.origin_y.get(),
        field.origin_z,
    )
    .map_err(map_mesh)
}

fn map_field(err: FieldError) -> BakeError {
    match err {
        FieldError::Height => BakeError::Height,
    }
}

fn map_mesh(err: MeshError) -> BakeError {
    match err {
        MeshError::Partition => BakeError::Partition,
        MeshError::PolyCap => BakeError::PolyCap,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::AgentProfile;
    use crate::tile::SolidBox;

    fn floor_box() -> SolidBox {
        SolidBox::try_new(0, 0, 0, 32_000, 200, 32_000).unwrap()
    }

    #[test]
    fn region_id_is_the_first_span_on_an_open_floor() {
        let boxes = [floor_box()];
        let input = BakeInput {
            profile: AgentProfile::walker_human(),
            tile_x: 0,
            tile_z: 0,
            origin_y: Millimetre::new(0),
            boxes: &boxes,
        };
        let (origin_x, origin_z) = tile_origin(0, 0).unwrap();
        let mut field = build_field(input.profile, origin_x, 0, origin_z, input.boxes).unwrap();
        partition(&mut field);
        let mut first = std::collections::BTreeMap::<u32, u32>::new();
        for (index, span) in field.spans.iter().enumerate() {
            if span.region == 0 {
                continue;
            }
            let id = u32::try_from(index).unwrap() + 1;
            first.entry(span.region).or_insert(id);
        }
        assert!(!first.is_empty());
        for (region, span_id) in first {
            assert_eq!(region, span_id);
        }
    }
}

//! Monotone regions, swept +X inside +Z.
//!
//! A region id is the 1-based compact-span index of the span that opened the
//! region. Recast's monotone pass then merges regions smaller than a sample
//! threshold. Both thresholds are 0 here, so the id stays the span the sweep
//! opened. The heightfield keeps a border of `radius` cells so a floor that
//! continues into the neighbour is not a ledge. Those border spans are null
//! area after erosion, and the contour on that line is the tile border.

use crate::heightfield::{Area, Field};

struct Sweep {
    /// 1-based span index of the first span in this row run.
    first_span: u32,
    /// Region id touched on the previous row. 0 means none. `u32::MAX` means
    /// the run touched two different regions and must open its own.
    nei: u32,
    /// How many spans in this run touched `nei`.
    ns: u32,
    id: u32,
}

const SPLIT: u32 = u32::MAX;

pub(crate) fn partition(field: &mut Field) {
    let span_count = field.spans.len();
    let mut src = vec![0u32; span_count];
    let depth = i32::from(field.depth);
    let mut sweeps = Vec::new();
    let mut hits = vec![0u32; span_count + 1];

    for z in 0..depth {
        sweeps.clear();
        sweeps.push(Sweep {
            first_span: 0,
            nei: 0,
            ns: 0,
            id: 0,
        });
        hits.fill(0);
        let mut row_ids = 1u32;
        sweep_row(field, &mut src, &mut sweeps, &mut hits, &mut row_ids, z);
        assign_ids(&mut sweeps, &hits, row_ids);
        remap_row(field, &sweeps, &mut src, z, row_ids);
    }

    for (span, region) in field.spans.iter_mut().zip(src) {
        span.region = region;
    }
}

fn sweep_row(
    field: &Field,
    src: &mut [u32],
    sweeps: &mut Vec<Sweep>,
    hits: &mut [u32],
    row_ids: &mut u32,
    z: i32,
) {
    let width = i32::from(field.width);
    for x in 0..width {
        let Some((start, count)) = cell_bounds(field, x, z) else {
            continue;
        };
        for offset in 0..count {
            let index = start + offset;
            if field.spans[index].area != Area::Walkable {
                continue;
            }
            let sweep_id = continue_or_open(field, src, sweeps, index, row_ids);
            note_below(field, src, sweeps, hits, index, sweep_id);
            src[index] = sweep_id;
        }
    }
}

fn continue_or_open(
    field: &Field,
    src: &[u32],
    sweeps: &mut Vec<Sweep>,
    index: usize,
    row_ids: &mut u32,
) -> u32 {
    if let Some(ai) = field.spans[index].con[0] {
        let neighbor = usize::try_from(ai).unwrap_or(0);
        let same_area = field.spans[neighbor].area == field.spans[index].area;
        if same_area && src[neighbor] != 0 {
            return src[neighbor];
        }
    }
    let sweep_id = *row_ids;
    *row_ids += 1;
    let first = u32::try_from(index).unwrap_or(0).saturating_add(1);
    sweeps.push(Sweep {
        first_span: first,
        nei: 0,
        ns: 0,
        id: 0,
    });
    sweep_id
}

fn note_below(
    field: &Field,
    src: &[u32],
    sweeps: &mut [Sweep],
    hits: &mut [u32],
    index: usize,
    sweep_id: u32,
) {
    let Some(ai) = field.spans[index].con[3] else {
        return;
    };
    let neighbor = usize::try_from(ai).unwrap_or(0);
    if field.spans[neighbor].area != field.spans[index].area {
        return;
    }
    let region = src[neighbor];
    if region == 0 {
        return;
    }
    let sweep = &mut sweeps[usize::try_from(sweep_id).unwrap_or(0)];
    if sweep.nei == 0 || sweep.nei == region {
        sweep.nei = region;
        sweep.ns += 1;
        let slot = usize::try_from(region).unwrap_or(0);
        if let Some(hit) = hits.get_mut(slot) {
            *hit += 1;
        }
    } else {
        sweep.nei = SPLIT;
    }
}

fn assign_ids(sweeps: &mut [Sweep], hits: &[u32], row_ids: u32) {
    let mut index = 1u32;
    while index < row_ids {
        let sweep = &mut sweeps[usize::try_from(index).unwrap_or(0)];
        let slot = usize::try_from(sweep.nei).unwrap_or(0);
        let hits_at = hits.get(slot).copied().unwrap_or(0);
        let inherited = sweep.nei != 0 && sweep.nei != SPLIT && hits_at == sweep.ns;
        sweep.id = if inherited {
            sweep.nei
        } else {
            sweep.first_span
        };
        index += 1;
    }
}

fn remap_row(field: &Field, sweeps: &[Sweep], src: &mut [u32], z: i32, row_ids: u32) {
    let width = i32::from(field.width);
    for x in 0..width {
        let Some((start, count)) = cell_bounds(field, x, z) else {
            continue;
        };
        for offset in 0..count {
            let index = start + offset;
            let row_id = src[index];
            if row_id > 0 && row_id < row_ids {
                src[index] = sweeps[usize::try_from(row_id).unwrap_or(0)].id;
            }
        }
    }
}

fn cell_bounds(field: &Field, x: i32, z: i32) -> Option<(usize, usize)> {
    if x < 0 || z < 0 {
        return None;
    }
    let linear = x + z * i32::from(field.width);
    let cell = field.cells.get(usize::try_from(linear).ok()?)?;
    let start = usize::try_from(cell.index).ok()?;
    Some((start, usize::from(cell.count)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::heightfield::{Area, Cell, CompactSpan, Field};

    fn grid(mask: &[&[u8]]) -> Field {
        let depth = u16::try_from(mask.len()).unwrap();
        let width = u16::try_from(mask[0].len()).unwrap();
        let mut cells = Vec::new();
        let mut spans = Vec::new();
        for (z, row) in mask.iter().enumerate() {
            for (x, cell) in row.iter().enumerate() {
                let index = u32::try_from(spans.len()).unwrap();
                if *cell == 1 {
                    spans.push(CompactSpan {
                        x: u16::try_from(x).unwrap(),
                        z: u16::try_from(z).unwrap(),
                        floor: 1,
                        ceiling: 100,
                        area: Area::Walkable,
                        con: [None; 4],
                        region: 0,
                    });
                    cells.push(Cell { index, count: 1 });
                } else {
                    cells.push(Cell { index, count: 0 });
                }
            }
        }
        let mut field = Field {
            origin_x: 0,
            origin_z: 0,
            width,
            depth,
            spans,
            cells,
        };
        connect4(&mut field);
        field
    }

    fn connect4(field: &mut Field) {
        let width = i32::from(field.width);
        let dirs = [(-1, 0), (0, 1), (1, 0), (0, -1)];
        for index in 0..field.spans.len() {
            let x = i32::from(field.spans[index].x);
            let z = i32::from(field.spans[index].z);
            for (dir, (dx, dz)) in dirs.iter().enumerate() {
                let nx = x + dx;
                let nz = z + dz;
                if nx < 0 || nz < 0 || nx >= width || nz >= i32::from(field.depth) {
                    continue;
                }
                let linear = usize::try_from(nx + nz * width).unwrap();
                let cell = &field.cells[linear];
                if cell.count == 1 {
                    field.spans[index].con[dir] = Some(cell.index);
                }
            }
        }
    }

    fn region_is_min_span(field: &Field) {
        let mut first = std::collections::BTreeMap::<u32, u32>::new();
        for (index, span) in field.spans.iter().enumerate() {
            if span.region == 0 {
                continue;
            }
            let id = u32::try_from(index).unwrap() + 1;
            first.entry(span.region).or_insert(id);
        }
        for (region, span_id) in first {
            assert_eq!(region, span_id, "region {region} opened at {span_id}");
        }
    }

    #[test]
    fn a_rectangle_is_one_region_opened_by_the_first_span() {
        let mut field = grid(&[&[1, 1, 1], &[1, 1, 1]]);
        partition(&mut field);
        assert!(field.spans.iter().all(|span| span.region == 1));
        region_is_min_span(&field);
    }

    #[test]
    fn a_gap_on_the_next_row_opens_two_regions() {
        let mut field = grid(&[&[1, 1, 1], &[1, 0, 1]]);
        partition(&mut field);
        let regions: Vec<u32> = field.spans.iter().map(|span| span.region).collect();
        // Spans in scan order: (0,0)=1, (1,0)=2, (2,0)=3, (0,1)=4, (2,1)=5.
        // The first row is one region. The second row cannot both inherit it.
        assert_eq!(regions, vec![1, 1, 1, 4, 5]);
        region_is_min_span(&field);
    }
}

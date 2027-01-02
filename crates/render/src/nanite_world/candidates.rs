use super::PoolSlice;

const SHIFT: u32 = 5;
const BLOCK: usize = 1 << SHIFT;

/// A block is either a repeated slice ([logical start, width], [instance,
/// cluster]) or an offset to literal pairs ([offset, 0]). Both use the
/// original dispatch indices so post-cull feedback stays in pool coordinates.
#[derive(Default)]
pub(crate) struct Candidates {
    pub(crate) data: Vec<[u32; 2]>,
    pub(crate) shift: u32,
    count: usize,
}

impl Candidates {
    pub(super) fn clear(&mut self) {
        self.data.clear();
        self.count = 0;
        self.shift = 0;
    }

    pub(crate) fn len(&self) -> usize {
        self.count
    }

    // A static instance can switch mesh slices without changing its
    // transform or material. The previous depth belongs to the old slice.
    pub(super) fn depth_key(&self, seed: u64) -> u64 {
        let mut key = seed ^ u64::try_from(self.count).unwrap_or(u64::MAX);
        for &[a, b] in &self.data {
            let word = u64::from(a) | (u64::from(b) << 32);
            key = (key.rotate_left(5) ^ word).wrapping_mul(0x517c_c1b7_2722_0a95);
        }
        key.max(1)
    }

    pub(super) fn reserve(&mut self, total: usize, runs: usize, explicit: usize) {
        let directory = total.div_ceil(BLOCK) * 2;
        // Each boundary can force at most one block to use literal pairs.
        let limit = directory + (runs + 1) * BLOCK + explicit;
        if limit < total && u32::try_from(total).is_ok() {
            self.shift = SHIFT;
            self.data.reserve(limit);
            self.data.resize(directory, [0; 2]);
        } else {
            self.data.reserve(total);
        }
    }

    #[inline]
    pub(super) fn push(&mut self, pair: [u32; 2]) {
        if self.shift != 0 && self.count.is_multiple_of(BLOCK) {
            self.data[self.count / BLOCK * 2][0] = u32::try_from(self.data.len()).unwrap_or(0);
        }
        self.data.push(pair);
        self.count += 1;
    }

    #[inline]
    pub(super) fn append(&mut self, first: u32, instances: usize, slice: PoolSlice) {
        let width = slice.cluster_count;
        let base = slice.cluster_base;
        if self.shift == 0 {
            for i in 0..u32::try_from(instances).unwrap_or(0) {
                self.data
                    .extend((base..base + width).map(|c| [first + i, c]));
            }
            self.count = self.data.len();
            return;
        }
        let start = self.count;
        let end = start + instances * usize::try_from(width).unwrap_or(0);
        let run = [u32::try_from(start).unwrap_or(0), width];
        while self.count < end {
            if self.count.is_multiple_of(BLOCK) && end - self.count >= BLOCK {
                let block_end = end / BLOCK * BLOCK;
                let slots = self.count / BLOCK * 2..block_end / BLOCK * 2;
                self.data[slots]
                    .as_chunks_mut::<2>()
                    .0
                    .fill([run, [first, base]]);
                self.count = block_end;
            } else {
                let offset = u32::try_from(self.count - start).unwrap_or(0);
                self.push([first + offset / width, base + offset % width]);
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn decoded(&self, index: usize) -> [u32; 2] {
        if self.shift == 0 {
            return self.data[index];
        }
        let at = (index >> self.shift) * 2;
        let [start, width] = self.data[at];
        if width == 0 {
            return self.data[usize::try_from(start).unwrap_or(0) + index % BLOCK];
        }
        let [instance, cluster] = self.data[at + 1];
        let offset = u32::try_from(index).unwrap_or(0) - start;
        [instance + offset / width, cluster + offset % width]
    }
}

#[test]
fn mixed_slices_keep_dispatch_order_across_blocks_and_recycled_frames() {
    let mut upload = Candidates::default();
    for copies in [1301, 1, 8, 17, 4096] {
        let mut expected = vec![[0, 47], [0, 48], [0, 49]];
        for instance in 1..=copies {
            expected.extend((250..269).map(|cluster| [instance, cluster]));
        }
        expected.extend((900..935).map(|cluster| [copies + 1, cluster]));
        let explicit = [[copies + 2, 45], [copies + 3, 4], [copies + 2, 32]];
        expected.extend(explicit);
        upload.clear();
        upload.reserve(expected.len(), 3, explicit.len());
        upload.append(
            0,
            1,
            PoolSlice {
                cluster_base: 47,
                cluster_count: 3,
            },
        );
        upload.append(
            1,
            usize::try_from(copies).unwrap_or(0),
            PoolSlice {
                cluster_base: 250,
                cluster_count: 19,
            },
        );
        upload.append(
            copies + 1,
            1,
            PoolSlice {
                cluster_base: 900,
                cluster_count: 35,
            },
        );
        for pair in explicit {
            upload.push(pair);
        }
        assert_eq!(upload.len(), expected.len());
        assert!(upload.data.len() <= expected.len());
        if copies > 1000 {
            assert!(upload.data.len() < expected.len() / 10);
        }
        for (index, pair) in expected.into_iter().enumerate() {
            assert_eq!(upload.decoded(index), pair, "candidate {index}");
        }
    }
}

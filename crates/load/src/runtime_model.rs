//! GCR4 wraps a v3 cluster record and a complete binary scene.
//! Both sections have independent 2 MiB zlib blocks. The trailer covers
//! the section boundary and all compressed bytes.
use crate::{sha256, CookedError, CookedError::Corrupt, GltfScene};
use flate2::{Decompress, FlushDecompress, Status};

pub const MAGIC: &[u8; 4] = b"GCR4";
pub const BLOCK: usize = 2 << 20;

/// Hash small assets directly. Large records use the ordered SHA-256
/// digests of eight contiguous stripes so verification can run in parallel.
/// The stripe layout is independent of the number of CPUs.
#[must_use]
pub fn checksum(body: &[u8]) -> [u8; 32] {
    if body.len() < 8 * BLOCK {
        return sha256(body);
    }
    let mut hashes = [[0; 32]; 8];
    std::thread::scope(|scope| {
        for (stripe, hash) in body.chunks(body.len().div_ceil(8)).zip(&mut hashes) {
            scope.spawn(move || *hash = sha256(stripe));
        }
    });
    let mut digest = crate::Sha256::new();
    digest.update(MAGIC);
    digest.update(&u64::try_from(body.len()).unwrap_or(u64::MAX).to_le_bytes());
    digest.update(hashes.as_flattened());
    digest.finish()
}

pub struct Model<'a> {
    geometry: &'a [u8],
    scene: &'a [u8],
}

fn word(data: &mut &[u8]) -> Result<usize, CookedError> {
    let (head, rest) = data.split_at_checked(4).ok_or(Corrupt("missing length"))?;
    *data = rest;
    usize::try_from(u32::from_le_bytes(
        head.try_into().map_err(|_| Corrupt("length"))?,
    ))
    .map_err(|_| Corrupt("overflow"))
}

impl<'a> Model<'a> {
    pub fn open(bytes: &'a [u8]) -> Result<Self, CookedError> {
        let (body, hash) = bytes
            .split_at_checked(bytes.len().saturating_sub(32))
            .ok_or(Corrupt("model length"))?;
        let mut sections = body.strip_prefix(MAGIC).ok_or(Corrupt("model magic"))?;
        if checksum(body) != hash {
            return Err(Corrupt("model checksum"));
        }
        let length = word(&mut sections)?;
        let (geometry, scene) = sections
            .split_at_checked(length)
            .ok_or(Corrupt("model index"))?;
        Ok(Self { geometry, scene })
    }

    pub fn geometry(&self) -> Result<Vec<u8>, CookedError> {
        unpack(self.geometry)
    }

    pub fn scene(&self) -> Result<GltfScene, CookedError> {
        crate::runtime_scene::decode(&unpack(self.scene)?)
    }
}

fn unpack(mut section: &[u8]) -> Result<Vec<u8>, CookedError> {
    let size = word(&mut section)?;
    let mut blocks = Vec::new();
    for _ in 0..size.div_ceil(BLOCK) {
        let len = word(&mut section)?;
        let (block, next) = section
            .split_at_checked(len)
            .ok_or(Corrupt("model block"))?;
        blocks.push(block);
        section = next;
    }
    if size == 0 || !section.is_empty() {
        return Err(Corrupt("model section length"));
    }
    let mut output = Vec::new();
    output
        .try_reserve_exact(size)
        .map_err(|_| Corrupt("model too large"))?;
    output.resize(size, 0);
    let workers = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(6);
    let stride = blocks.len().div_ceil(workers);
    std::thread::scope(|scope| {
        let mut tasks = Vec::new();
        for (group, dest) in blocks.chunks(stride).zip(output.chunks_mut(stride * BLOCK)) {
            if stride == blocks.len() {
                inflate(group, dest)?;
            } else {
                tasks.push(scope.spawn(move || inflate(group, dest)));
            }
        }
        for task in tasks {
            task.join().map_err(|_| Corrupt("model decoder worker"))??;
        }
        Ok::<_, CookedError>(())
    })?;
    Ok(output)
}

fn inflate(group: &[&[u8]], dest: &mut [u8]) -> Result<(), CookedError> {
    for (block, out) in group.iter().zip(dest.chunks_mut(BLOCK)) {
        let mut decoder = Decompress::new(true);
        let status = decoder
            .decompress(block, out, FlushDecompress::Finish)
            .map_err(|_| Corrupt("invalid compressed block"))?;
        if status != Status::StreamEnd
            || usize::try_from(decoder.total_out()) != Ok(out.len())
            || usize::try_from(decoder.total_in()) != Ok(block.len())
        {
            return Err(Corrupt("bad model block size"));
        }
    }
    Ok(())
}

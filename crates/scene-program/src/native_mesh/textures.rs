//! Shared cache for source and GPU requests. A smaller preview can be
//! derived from an existing full image. The GPU never takes a reduced map.
use genos_scene::SnapshotTexture;
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
    time::SystemTime,
};

const MAX_CACHED_TEXTURES: usize = 96;
const MAX_CACHED_BYTES: usize = 512 * 1024 * 1024;
const FULL: u32 = u32::MAX;

struct Entry {
    modified: SystemTime,
    limit: u32,
    image: Arc<SnapshotTexture>,
}

struct TextureCache {
    entries: VecDeque<Entry>,
    bytes: usize,
}

impl TextureCache {
    fn get(&mut self, path: &str, modified: SystemTime, limit: u32) -> Option<Arc<SnapshotTexture>> {
        let pos = self
            .entries
            .iter()
            .rposition(|e| e.image.path == path && e.modified == modified && e.limit == limit)?;
        let entry = self.entries.remove(pos)?;
        let result = entry.image.clone();
        self.entries.push_back(entry);
        Some(result)
    }

    fn insert(&mut self, modified: SystemTime, limit: u32, image: Arc<SnapshotTexture>) {
        let size = image.rgba.len();
        if size > MAX_CACHED_BYTES {
            return;
        }
        while self.bytes + size > MAX_CACHED_BYTES || self.entries.len() >= MAX_CACHED_TEXTURES {
            let Some(old) = self.entries.pop_front() else { break };
            self.bytes -= old.image.rgba.len();
        }
        self.bytes += size;
        self.entries.push_back(Entry { modified, limit, image });
    }
}

/// Decode any three independent sibling maps with at most two extra workers.
/// Only the current thread reads thread-local preview state.
pub(crate) fn together<T: Send, U: Send, V>(
    a: impl FnOnce() -> Option<T> + Send,
    b: impl FnOnce() -> Option<U> + Send,
    c: impl FnOnce() -> V,
) -> (Option<T>, Option<U>, V) {
    let (mut first, mut second) = (None, None);
    let third = std::thread::scope(|scope| {
        scope.spawn(|| first = a());
        scope.spawn(|| second = b());
        c()
    });
    (first, second, third)
}

/// Cache the original and any requested reduction under distinct keys.
pub(crate) fn texture_at(path: &str, longest: u32) -> Option<Arc<SnapshotTexture>> {
    static KEPT: Mutex<TextureCache> = Mutex::new(TextureCache {
        entries: VecDeque::new(),
        bytes: 0,
    });
    let cache = || KEPT.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let modified = std::fs::metadata(path).ok()?.modified().ok();
    let full = if let Some(when) = modified {
        let mut kept = cache();
        if let Some(image) = kept.get(path, when, longest) {
            return Some(image);
        }
        let image = kept.get(path, when, FULL);
        if image.as_ref().is_some_and(|t| t.width.max(t.height) <= longest) {
            return image;
        }
        image
    } else {
        None
    };
    let source = if let Some(image) = full {
        image
    } else {
        let image = genos_load::decode_image(&std::fs::read(path).ok()?).ok()?;
        Arc::new(SnapshotTexture {
            path: path.to_owned(),
            width: image.width,
            height: image.height,
            rgba: image.pixels,
        })
    };
    // Do not pin every high-resolution source used to make a thumbnail.
    let mut limit = FULL;
    let mut current = source;
    while current.width.max(current.height) > longest && current.width % 2 == 0 && current.height % 2 == 0 {
        current = Arc::new(SnapshotTexture {
            path: path.to_owned(),
            width: current.width / 2,
            height: current.height / 2,
            rgba: halve(&current.rgba, current.width, current.height),
        });
        limit = longest;
    }
    if let Some(when) = modified {
        cache().insert(when, limit, current.clone());
    }
    Some(current)
}

/// The image at half size, each pixel the mean of four.
fn halve(rgba: &[u8], width: u32, height: u32) -> Vec<u8> {
    let (Ok(w), Ok(h)) = (usize::try_from(width), usize::try_from(height)) else {
        return Vec::new();
    };
    let mut out = vec![0; w * h];
    for (pair, row) in rgba.chunks_exact(w * 8).zip(out.chunks_exact_mut(w * 2)) {
        let (top, bottom) = pair.split_at(w * 4);
        for ((a, b), dst) in top
            .as_chunks::<8>()
            .0
            .iter()
            .zip(bottom.as_chunks::<8>().0)
            .zip(row.as_chunks_mut::<4>().0)
        {
            for i in 0..4 {
                let sum = u16::from(a[i]) + u16::from(a[i + 4]) + u16::from(b[i]) + u16::from(b[i + 4]);
                dst[i] = u8::try_from(sum / 4).unwrap_or(u8::MAX);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn reduction_averages_each_channel_in_adjacent_rows_and_columns() {
        let pixels: Vec<u8> = (0..32).collect();
        assert_eq!(super::halve(&pixels, 4, 2), [10, 11, 12, 13, 18, 19, 20, 21]);
        assert_eq!(super::halve(&[255; 16], 2, 2), [255; 4]);
    }
}

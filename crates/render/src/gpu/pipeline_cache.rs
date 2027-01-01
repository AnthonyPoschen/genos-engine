//! Keep Vulkan's opaque cache separate per compatible device. A software
//! rendering run can otherwise replace megabytes of compiled GPU code with
//! just the 32-byte header returned by the software driver.
use super::{check, Gpu, Handle, VK_SUCCESS};
use std::ffi::c_void;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

const HEADER_BYTES: usize = 32;
const DIR: &str = "genos-debug/pipeline-cache";
const LEGACY: &str = "vk-pipeline-cache.bin";

pub(super) struct DiskCache {
    header: [u8; HEADER_BYTES],
    path: PathBuf,
    saved_size: usize,
    checkpointed: bool,
}

impl DiskCache {
    pub(super) fn from_properties(properties: &[u8], cache: Option<&Path>) -> Self {
        // VkPhysicalDeviceProperties starts with five native u32s, then
        // deviceName[256] and pipelineCacheUUID[16]. Cache headers are LE.
        let word = |start: usize| {
            let mut bytes = [0; 4];
            bytes.copy_from_slice(&properties[start..start + 4]);
            u32::from_ne_bytes(bytes)
        };
        let vendor = word(8);
        let device = word(12);
        let mut uuid = [0; 16];
        uuid.copy_from_slice(&properties[276..292]);
        let mut header = [0u8; HEADER_BYTES];
        header[..4].copy_from_slice(&32u32.to_le_bytes());
        header[4..8].copy_from_slice(&1u32.to_le_bytes());
        header[8..12].copy_from_slice(&vendor.to_le_bytes());
        header[12..16].copy_from_slice(&device.to_le_bytes());
        header[16..].copy_from_slice(&uuid);
        let id = u128::from_be_bytes(uuid);
        let path = cache.unwrap_or_else(|| Path::new(DIR)).join(format!(
            "vk-pipeline-cache-{vendor:08x}-{device:08x}-{id:032x}.bin"
        ));
        Self {
            header,
            path,
            saved_size: 0,
            checkpointed: false,
        }
    }

    fn usable(&self, bytes: &[u8]) -> bool {
        bytes.len() > HEADER_BYTES && bytes.starts_with(&self.header)
    }

    fn load(&mut self) -> Vec<u8> {
        // Read the original shared cache once if compatible. A successful
        // draw will write it to the device-specific path.
        for path in [self.path.clone(), self.path.with_file_name(LEGACY)] {
            match fs::read(&path) {
                Ok(bytes) if self.usable(&bytes) => {
                    if path == self.path {
                        self.saved_size = bytes.len();
                    }
                    eprintln!(
                        "genos-startup pipeline cache: loaded {} B from {}",
                        bytes.len(),
                        path.display()
                    );
                    return bytes;
                }
                Ok(_) => eprintln!(
                    "genos-startup pipeline cache: ignored empty or incompatible {}",
                    path.display()
                ),
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => eprintln!(
                    "genos-startup pipeline cache: read {} failed: {e}",
                    path.display()
                ),
            }
        }
        eprintln!("genos-startup pipeline cache: new {}", self.path.display());
        Vec::new()
    }

    fn store(&mut self, bytes: &[u8]) -> io::Result<()> {
        if !self.usable(bytes) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "empty or incompatible cache",
            ));
        }
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let serial = NEXT.fetch_add(1, Ordering::Relaxed);
        let tmp = self
            .path
            .with_extension(format!("{}.{}.tmp", std::process::id(), serial));
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        // Each writer owns its staging file. The published cache stays
        // readable if another instance quits or a write fails partway.
        let mut file = fs::File::create_new(&tmp)?;
        let written = file.write_all(bytes);
        drop(file);
        if let Err(e) = written.and_then(|()| fs::rename(&tmp, &self.path)) {
            let _ = fs::remove_file(tmp);
            return Err(e);
        }
        self.saved_size = bytes.len();
        Ok(())
    }
}

impl Gpu {
    pub(super) fn create_pipeline_cache(&mut self) -> Result<(), String> {
        #[repr(C)]
        struct Info {
            s_type: i32,
            next: *const c_void,
            flags: u32,
            size: usize,
            data: *const c_void,
        }
        let create = |bytes: &[u8]| -> Result<Handle, String> {
            let info = Info {
                s_type: 17,
                next: std::ptr::null(),
                flags: 0,
                size: bytes.len(),
                data: if bytes.is_empty() {
                    std::ptr::null()
                } else {
                    bytes.as_ptr().cast()
                },
            };
            let mut cache = std::ptr::null_mut();
            // SAFETY: The device is live. The create info and its optional
            // initial bytes outlive the call, and cache is an output slot.
            let status = unsafe {
                (self.fns.create_pipeline_cache)(
                    self.device,
                    std::ptr::from_ref(&info).cast(),
                    std::ptr::null(),
                    &mut cache,
                )
            };
            check(status, "pipeline cache")?;
            Ok(cache)
        };
        let initial = self.pipeline_cache_disk.load();
        self.pipeline_cache = match create(&initial) {
            Err(err) if !initial.is_empty() => {
                eprintln!("genos-startup {err}, retrying with an empty cache");
                self.pipeline_cache_disk.saved_size = 0;
                create(&[])?
            }
            result => result?,
        };
        Ok(())
    }

    /// Save the opening scene's pipelines even if the editor later exits
    /// without normal teardown. The normal quit path saves late additions.
    pub(super) fn checkpoint_pipeline_cache(&mut self) {
        if !self.pipeline_cache_disk.checkpointed {
            self.pipeline_cache_disk.checkpointed = true;
            self.save_pipeline_cache();
        }
    }

    pub(super) fn save_pipeline_cache(&mut self) {
        if self.pipeline_cache.is_null() || self.device.is_null() {
            return;
        }
        let mut size = 0;
        // SAFETY: Both handles are live. A null output requests the byte count.
        let status = unsafe {
            (self.fns.get_pipeline_cache_data)(
                self.device,
                self.pipeline_cache,
                &mut size,
                std::ptr::null_mut(),
            )
        };
        if status != VK_SUCCESS {
            eprintln!("genos-startup pipeline cache: size query failed: {status}");
            return;
        }
        if size <= HEADER_BYTES || size == self.pipeline_cache_disk.saved_size {
            return;
        }
        let mut data = vec![0; size];
        // SAFETY: The input count matches the writable buffer capacity.
        let result = unsafe {
            (self.fns.get_pipeline_cache_data)(
                self.device,
                self.pipeline_cache,
                &mut size,
                data.as_mut_ptr(),
            )
        };
        if result != VK_SUCCESS {
            eprintln!("genos-startup pipeline cache: readback failed: {result}");
            return;
        }
        data.truncate(size);
        let result = self.pipeline_cache_disk.store(&data);
        let path = self.pipeline_cache_disk.path.display();
        match result {
            Ok(()) => eprintln!(
                "genos-startup pipeline cache: saved {} B to {path}",
                data.len()
            ),
            Err(e) => eprintln!("genos-startup pipeline cache: save {path} failed: {e}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{fs, io, DiskCache, Path, LEGACY};

    fn fixture(vendor: u32, device: u32, uuid: u8) -> DiskCache {
        let mut properties = [0; 292];
        properties[8..12].copy_from_slice(&vendor.to_ne_bytes());
        properties[12..16].copy_from_slice(&device.to_ne_bytes());
        properties[276..292].fill(uuid);
        DiskCache::from_properties(&properties, None)
    }

    #[test]
    fn header_and_path_track_vendor_device_and_compatible_driver() {
        let cache = fixture(0x10de, 0x2786, 3);
        let bytes = [&cache.header[..], &[7]].concat();
        assert!(cache.usable(&bytes));
        assert!(!cache.usable(&bytes[..32]));
        assert!(!cache.usable(&bytes[..31]));
        for at in [0, 4] {
            let mut invalid = bytes.clone();
            invalid[at] ^= 1;
            assert!(!cache.usable(&invalid));
        }
        for other in [
            fixture(0, 0x2786, 3),
            fixture(0x10de, 0, 3),
            fixture(0x10de, 0x2786, 4),
        ] {
            assert_ne!(cache.path, other.path);
            assert!(!other.usable(&bytes));
        }
    }

    #[test]
    fn legacy_import_survives_switching_drivers_and_partial_writes() -> io::Result<()> {
        let dir =
            Path::new("genos-debug").join(format!("pipeline-cache-test-{}", std::process::id()));
        fs::create_dir_all(&dir)?;
        let mut hardware = fixture(1, 2, 3);
        let mut software = fixture(4, 5, 6);
        for cache in [&mut hardware, &mut software] {
            cache.path = dir.join(cache.path.file_name().unwrap_or_default());
        }
        let original = [&hardware.header[..], &[1, 2]].concat();
        fs::write(dir.join(LEGACY), &original)?;
        assert_eq!(hardware.load(), original);
        assert_eq!(hardware.saved_size, 0);
        assert_eq!(software.load(), []);
        hardware.store(&original)?;
        let other = [&software.header[..], &[3]].concat();
        software.store(&other)?;
        fs::write(hardware.path.with_extension("tmp"), b"partial")?;
        assert!(hardware.store(&original[..32]).is_err());
        assert_eq!(hardware.load(), original);
        assert_eq!(software.load(), other);
        let updated = [&hardware.header[..], &[7, 8, 9]].concat();
        hardware.store(&updated)?;
        assert_eq!(hardware.load(), updated);
        fs::remove_dir_all(dir)
    }
}

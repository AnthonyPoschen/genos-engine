use std::{
    ffi::c_void,
    fs::{File, OpenOptions},
    io::{self, Write},
    os::{fd::AsRawFd, unix::fs::OpenOptionsExt},
    ptr::NonNull,
};
unsafe extern "C" {
    fn mmap(addr: *mut c_void, len: usize, prot: i32, flags: i32, fd: i32, off: i64)
        -> *mut c_void;
    fn munmap(addr: *mut c_void, len: usize) -> i32;
    fn madvise(addr: *mut c_void, len: usize, advice: i32) -> i32;
    fn posix_fadvise(fd: i32, off: i64, len: i64, advice: i32) -> i32;
}

#[derive(Debug)]
pub struct Mapping {
    file: File,
    addr: NonNull<u8>,
    size: usize,
}
// SAFETY: The anonymous file has no other owner. No writes or size changes after mapping.
// The last Arc releases the read-only mapping after all readers finish.
unsafe impl Send for Mapping {}
// SAFETY: Shared readers only see immutable bytes. Advice changes residency, never data.
unsafe impl Sync for Mapping {}
impl Mapping {
    pub fn new(bytes: &[u8]) -> io::Result<Self> {
        Self::write(|file| file.write_all(bytes))
    }

    /// Build an immutable temporary mapping without a second full-size buffer.
    pub fn write(encode: impl FnOnce(&mut dyn Write) -> io::Result<()>) -> io::Result<Self> {
        const O_TMPFILE: i32 = 0o20_200_000;
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .mode(0o600)
            .custom_flags(O_TMPFILE)
            .open(std::env::temp_dir())?;
        encode(&mut file)?;
        file.sync_data()?;
        let size = usize::try_from(file.metadata()?.len())
            .map_err(|_| io::Error::other("page file too large"))?;
        if size == 0 || size > isize::MAX.unsigned_abs() {
            return Err(io::Error::other("invalid page file length"));
        }
        // SAFETY: The file holds size initialized bytes. A private read-only view cannot modify them.
        let raw = unsafe { mmap(std::ptr::null_mut(), size, 1, 2, file.as_raw_fd(), 0) };
        if raw.addr() == usize::MAX {
            return Err(io::Error::last_os_error());
        }
        let Some(addr) = NonNull::new(raw.cast()) else {
            // SAFETY: mmap succeeded but the address cannot back a Rust slice.
            unsafe {
                munmap(raw, size);
            }
            return Err(io::Error::other("null page mapping"));
        };
        Ok(Self { file, addr, size })
    }
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        // SAFETY: The mapped range stays readable until this owner drops.
        unsafe { std::slice::from_raw_parts(self.addr.as_ptr(), self.size) }
    }
    #[must_use]
    pub fn advise(&self, start: usize, end: usize, warm: bool) -> bool {
        const POPULATE_READ: i32 = 22;
        const DONTNEED: i32 = 4;
        let len = end.min(self.size).saturating_sub(start);
        if len == 0 {
            return true;
        }
        let address = self.addr.as_ptr().wrapping_add(start).cast();
        if warm {
            // SAFETY: len is bounded by the remaining mapping. Population only faults pages in.
            if unsafe { madvise(address, len, POPULATE_READ) } != 0 {
                for page in self.bytes()[start..start + len].chunks(4096) {
                    std::hint::black_box(page[0]);
                }
            }
            return true;
        }
        let (Ok(offset), Ok(length)) = (i64::try_from(start), i64::try_from(len)) else {
            return false;
        };
        // SAFETY: The bounded range is clean, private and read-only. Refaults see the same bytes.
        unsafe {
            madvise(address, len, DONTNEED) == 0
                && posix_fadvise(self.file.as_raw_fd(), offset, length, DONTNEED) == 0
        }
    }
}
impl Drop for Mapping {
    fn drop(&mut self) {
        // SAFETY: The final owner releases exactly the original mapping.
        unsafe {
            munmap(self.addr.as_ptr().cast(), self.size);
        }
    }
}

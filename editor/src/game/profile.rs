//! Hardware categories only. Do not collect account, machine or device identifiers.
use std::env::consts::{ARCH, OS};

#[cfg(target_arch = "x86_64")]
fn cpu() -> String {
    use std::arch::x86_64::__cpuid;
    if __cpuid(0x8000_0000).eax < 0x8000_0004 {
        return ARCH.into();
    }
    let mut name = Vec::with_capacity(48);
    for leaf in 0x8000_0002..=0x8000_0004 {
        let r = __cpuid(leaf);
        for word in [r.eax, r.ebx, r.ecx, r.edx] {
            name.extend(word.to_le_bytes());
        }
    }
    String::from_utf8_lossy(&name)
        .trim_matches('\0')
        .trim()
        .into()
}

#[cfg(target_os = "macos")]
fn sysctl(key: &str) -> Option<String> {
    let output = std::process::Command::new("/usr/sbin/sysctl")
        .args(["-n", key])
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

#[cfg(all(not(target_arch = "x86_64"), target_os = "macos"))]
fn cpu() -> String {
    sysctl("machdep.cpu.brand_string").unwrap_or_else(|| ARCH.into())
}

#[cfg(not(any(target_arch = "x86_64", target_os = "macos")))]
fn cpu() -> String {
    ARCH.into()
}

#[cfg(target_os = "windows")]
fn ram() -> Option<u64> {
    #[link(name = "kernel32")]
    extern "system" {
        fn GlobalMemoryStatusEx(status: *mut u64) -> i32;
    }
    // MEMORYSTATUSEX starts with two DWORDs and seven DWORDLONGs.
    let mut status = [0u64; 8];
    status[0] = std::mem::size_of_val(&status) as u64;
    // SAFETY: the aligned buffer has the full struct size and is writable for this call.
    (unsafe { GlobalMemoryStatusEx(status.as_mut_ptr()) } != 0).then_some(status[1])
}

#[cfg(target_os = "macos")]
fn ram() -> Option<u64> {
    sysctl("hw.memsize")?.parse().ok()
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn ram() -> Option<u64> {
    let info = std::fs::read_to_string("/proc/meminfo").ok()?;
    let total = info.lines().find_map(|s| s.strip_prefix("MemTotal:"))?;
    total
        .split_whitespace()
        .next()?
        .parse::<u64>()
        .ok()?
        .checked_mul(1024)
}

pub(super) fn hardware() -> String {
    let threads = std::thread::available_parallelism().map_or(0, std::num::NonZero::get);
    let memory = ram().map_or_else(|| "unknown".into(), |n| n.to_string());
    format!("PROFILE version=1 os={OS} arch={ARCH} cpu={:?} logical_threads={threads} ram_bytes={memory}", cpu())
}

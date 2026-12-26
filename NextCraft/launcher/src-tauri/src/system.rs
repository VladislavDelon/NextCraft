//! Host system information for the Performance/Java pages and the AUTO
//! memory recommender. Windows values come from real Win32 APIs
//! (GlobalMemoryStatusEx / GetSystemInfo); other platforms fall back to
//! std::thread::available_parallelism.

use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemInfo {
    pub os: String,
    pub os_version: String,
    pub arch: String,
    /// Total physical RAM in bytes.
    pub total_ram_bytes: u64,
    /// Currently available physical RAM in bytes (best effort).
    pub available_ram_bytes: u64,
    pub cpu_cores: u32,
    /// Logical processors (incl. SMT) when known.
    pub logical_cpus: u32,
}

#[cfg(windows)]
fn memory_status() -> Option<(u64, u64)> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    unsafe {
        let mut status: MEMORYSTATUSEX = std::mem::zeroed();
        status.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut status) == 0 {
            return None;
        }
        Some((
            status.ullTotalPhys,
            status.ullAvailPhys,
        ))
    }
}

#[cfg(windows)]
fn system_info() -> SystemInfo {
    use windows_sys::Win32::System::SystemInformation::{GetSystemInfo, SYSTEM_INFO};
    let (total, avail) = memory_status().unwrap_or((0, 0));
    let mut info: SYSTEM_INFO = unsafe { std::mem::zeroed() };
    unsafe { GetSystemInfo(&mut info) };
    let os = os_info::get();
    SystemInfo {
        os: os.os_type().to_string(),
        os_version: os.version().to_string(),
        arch: std::env::consts::ARCH.to_string(),
        total_ram_bytes: total,
        available_ram_bytes: avail,
        cpu_cores: info.dwNumberOfProcessors,
        logical_cpus: info.dwNumberOfProcessors,
    }
}

#[cfg(not(windows))]
fn system_info() -> SystemInfo {
    let os = os_info::get();
    SystemInfo {
        os: os.os_type().to_string(),
        os_version: os.version().to_string(),
        arch: std::env::consts::ARCH.to_string(),
        total_ram_bytes: 0,
        available_ram_bytes: 0,
        cpu_cores: std::thread::available_parallelism()
            .map(|n| n.get() as u32)
            .unwrap_or(0),
        logical_cpus: std::thread::available_parallelism()
            .map(|n| n.get() as u32)
            .unwrap_or(0),
    }
}

pub fn detect() -> SystemInfo {
    system_info()
}

/// Recommended Minecraft heap in MB for AUTO mode.
///
/// Heuristic: ~25% of total RAM, clamped to [2048, 8192] MB, and never more
/// than ~50% of currently available RAM minus a 2 GB OS reserve. Always
/// leaves headroom — Minecraft never gets the whole machine.
pub fn recommended_memory_mb(info: &SystemInfo) -> u32 {
    if info.total_ram_bytes == 0 {
        return 4096;
    }
    let total_mb = info.total_ram_bytes / (1024 * 1024);
    let mut recommended = (total_mb / 4).clamp(2048, 8192) as u32;
    if info.available_ram_bytes > 0 {
        let avail_mb = info.available_ram_bytes / (1024 * 1024);
        // Reserve 2 GB for OS + other apps.
        let safe = avail_mb.saturating_sub(2048);
        recommended = recommended.min((safe / 2).max(1024) as u32);
    }
    recommended.clamp(1024, 16384)
}

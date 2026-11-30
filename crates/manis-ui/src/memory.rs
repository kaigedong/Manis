//! Low-overhead, Activity-Monitor-accurate process memory sampling.
//!
//! - macOS: reads `proc_pid_rusage(RUSAGE_INFO_V4).ri_phys_footprint` via `libproc`, matching
//!   Activity Monitor's "Memory" column (heap + compressed + Metal/IOSurface footprint).
//! - Linux: reads proportional set size (`Pss:`) from `/proc/self/smaps_rollup`, falling back to
//!   `VmRSS:` from `/proc/self/status`.
//! - Windows: reads the process working set via `memory-stats`.

/// Point-in-time memory snapshot for the Manis UI process and Mihomo core.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct MemorySnapshot {
    /// Physical memory footprint of the Manis desktop UI process in bytes.
    pub ui_bytes: Option<u64>,
    /// Live Go heap memory (`inuse`) reported by Mihomo's `/memory` endpoint in bytes.
    pub kernel_bytes: Option<u64>,
}

impl MemorySnapshot {
    /// Reports whether the snapshot changed visibly enough to justify redrawing the telemetry card.
    ///
    /// Thresholding to 0.1 MiB buckets matches `format_bytes`'s one-decimal display resolution and
    /// avoids noisy redraws on tiny allocator fluctuations.
    #[must_use]
    pub(crate) fn changed_visibly(self, other: Self) -> bool {
        display_bucket(self.ui_bytes) != display_bucket(other.ui_bytes)
            || display_bucket(self.kernel_bytes) != display_bucket(other.kernel_bytes)
    }
}

fn display_bucket(bytes: Option<u64>) -> Option<u64> {
    const TENTH_MIB: u64 = (1024 * 1024) / 10;
    bytes.map(|value| value / TENTH_MIB)
}

/// Samples the current Manis UI process's physical memory footprint in bytes.
#[must_use]
pub(crate) fn sample_ui_memory_bytes() -> Option<u64> {
    #[cfg(target_os = "macos")]
    {
        sample_macos_phys_footprint(std::process::id())
    }
    #[cfg(target_os = "linux")]
    {
        sample_linux_proc_memory_bytes(std::path::Path::new("/proc/self"))
    }
    #[cfg(target_os = "windows")]
    {
        memory_stats::memory_stats()
            .map(|stats| u64::try_from(stats.physical_mem).unwrap_or(u64::MAX))
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        None
    }
}

#[cfg(target_os = "macos")]
fn sample_macos_phys_footprint(pid: u32) -> Option<u64> {
    let pid = i32::try_from(pid).ok()?;
    let usage =
        libproc::libproc::pid_rusage::pidrusage::<libproc::libproc::pid_rusage::RUsageInfoV4>(pid)
            .ok()?;
    (usage.ri_phys_footprint > 0).then_some(usage.ri_phys_footprint)
}

#[cfg(any(target_os = "linux", test))]
fn parse_proc_kib_field(contents: &str, field_prefix: &str) -> Option<u64> {
    for line in contents.lines() {
        let Some(rest) = line.strip_prefix(field_prefix) else {
            continue;
        };
        let kib = rest.split_whitespace().next()?.parse::<u64>().ok()?;
        return kib.checked_mul(1024);
    }
    None
}

#[cfg(target_os = "linux")]
fn sample_linux_proc_memory_bytes(proc_dir: &std::path::Path) -> Option<u64> {
    if let Ok(rollup) = std::fs::read_to_string(proc_dir.join("smaps_rollup"))
        && let Some(pss) = parse_proc_kib_field(&rollup, "Pss:")
    {
        return Some(pss);
    }
    let status = std::fs::read_to_string(proc_dir.join("status")).ok()?;
    parse_proc_kib_field(&status, "VmRSS:")
}

#[cfg(test)]
mod tests {
    use super::{MemorySnapshot, parse_proc_kib_field, sample_ui_memory_bytes};

    #[test]
    fn sample_ui_memory_returns_positive_physical_footprint() {
        let bytes = sample_ui_memory_bytes().expect("current process memory should be readable");
        assert!(
            bytes > 1024 * 1024,
            "test process physical footprint should exceed 1 MiB, got {bytes}"
        );
    }

    #[test]
    fn linux_proc_kib_parser_extracts_pss_and_vmrss() {
        let rollup = "555555554000-7ffffffff000 ---p 00000000 00:00 0 [rollup]\n\
                      Rss:               61440 kB\n\
                      Pss:               48128 kB\n";
        assert_eq!(parse_proc_kib_field(rollup, "Pss:"), Some(48_128 * 1024));

        let status = "Name:\tmanis-ui\nVmRSS:\t   52000 kB\n";
        assert_eq!(parse_proc_kib_field(status, "VmRSS:"), Some(52_000 * 1024));
        assert_eq!(parse_proc_kib_field(status, "Missing:"), None);
    }

    #[test]
    fn memory_snapshot_change_detection_filters_tiny_noise() {
        let base = MemorySnapshot {
            ui_bytes: Some(50 * 1024 * 1024),
            kernel_bytes: Some(20 * 1024 * 1024),
        };
        let jitter = MemorySnapshot {
            ui_bytes: Some(50 * 1024 * 1024 + 16 * 1024),
            kernel_bytes: Some(20 * 1024 * 1024 + 8 * 1024),
        };
        assert!(!base.changed_visibly(jitter));

        let real_change = MemorySnapshot {
            ui_bytes: Some(51 * 1024 * 1024),
            kernel_bytes: Some(20 * 1024 * 1024),
        };
        assert!(base.changed_visibly(real_change));
    }
}

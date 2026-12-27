//! Local device information. Do not query host names, device identifiers or account information.
use serde::Serialize;
use ts_rs::TS;

#[derive(Debug, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CareDevice {
    platform: String,
    os_version: Option<String>,
    cpu_model: Option<String>,
    architecture: String,
    logical_processors: Option<usize>,
    #[serde(rename = "totalMemoryMiB")]
    total_memory_mib: Option<u64>,
    uptime_seconds: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    battery_percent: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    thermal_pressure: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    cpu_celsius: Option<i32>,
}

pub(crate) fn details() -> CareDevice {
    let (os_version, cpu_model) = platform();
    CareDevice {
        platform: std::env::consts::OS.into(),
        os_version,
        cpu_model,
        architecture: std::env::consts::ARCH.into(),
        logical_processors: std::thread::available_parallelism().ok().map(|n| n.get()),
        total_memory_mib: ff_jobs::memory::measured_total().filter(|n| *n <= super::MAX_BYTES),
        battery_percent: battery_level(),
        thermal_pressure: thermal_pressure(),
        cpu_celsius: cpu_temperature(),
        uptime_seconds: uptime().filter(|n| *n <= super::MAX_BYTES),
    }
}

#[cfg(target_os = "macos")]
fn battery_level() -> Option<u8> {
    super::macos::battery_level()
}

#[cfg(windows)]
fn battery_level() -> Option<u8> {
    use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: the OS writes a single status block supplied by the caller.
    if unsafe { GetSystemPowerStatus(&mut status) } == 0 || status.BatteryFlag & 128 != 0 {
        return None;
    }
    (status.BatteryLifePercent <= 100).then_some(status.BatteryLifePercent)
}

#[cfg(target_os = "linux")]
fn short_value(path: &std::path::Path, key: &str) -> Option<String> {
    use std::io::Read;
    let mut s = String::new();
    std::fs::File::open(path.join(key))
        .ok()?
        .take(65)
        .read_to_string(&mut s)
        .ok()?;
    (s.len() <= 64).then(|| s.trim().into())
}

#[cfg(target_os = "linux")]
fn battery_level() -> Option<u8> {
    let mut found = None;
    let entries = std::fs::read_dir("/sys/class/power_supply").ok()?;
    for (index, entry) in entries.enumerate() {
        if index >= 32 {
            return None;
        }
        let path = entry.ok()?.path();
        if short_value(&path, "type")?.as_str() != "Battery" || short_value(&path, "scope").as_deref() == Some("Device")
        {
            continue;
        }
        // Combining percentages from different battery capacities is misleading.
        if found.is_some() {
            return None;
        }
        found = Some(short_value(&path, "capacity")?.parse::<u8>().ok()?);
    }
    found.filter(|n| *n <= 100)
}

#[cfg(any(test, target_os = "linux"))]
fn celsius(kind: &str, value: &str) -> Option<i32> {
    if !matches!(
        kind,
        "x86_pkg_temp" | "cpu-thermal" | "cpu_thermal" | "cpu-thermal-zone"
    ) {
        return None;
    }
    let n = value.parse::<i32>().ok()?;
    (1000..=150000).contains(&n).then(|| (n + 500) / 1000)
}

#[cfg(target_os = "linux")]
fn cpu_temperature() -> Option<i32> {
    (0..32)
        .filter_map(|index| {
            let p = std::path::PathBuf::from(format!("/sys/class/thermal/thermal_zone{index}"));
            celsius(&short_value(&p, "type")?, &short_value(&p, "temp")?)
        })
        .max()
}
#[cfg(not(target_os = "linux"))]
fn cpu_temperature() -> Option<i32> {
    None
}

#[cfg(target_os = "macos")]
pub(super) fn thermal_pressure() -> Option<&'static str> {
    use objc2_foundation::{NSProcessInfo, NSProcessInfoThermalState as State};
    match NSProcessInfo::processInfo().thermalState() {
        State::Nominal => Some("Normal"),
        State::Fair => Some("Elevated"),
        State::Serious => Some("High"),
        State::Critical => Some("Critical"),
        _ => None,
    }
}
#[cfg(not(target_os = "macos"))]
pub(super) fn thermal_pressure() -> Option<&'static str> {
    None
}

// Report only the numeric release, excluding local kernel suffixes and vendor text.
fn release(s: &str) -> Option<String> {
    let mut parts = s.split('.');
    if !matches!(parts.clone().count(), 1..=4)
        || !parts.all(|p| (1..=6).contains(&p.len()) && p.bytes().all(|c| c.is_ascii_digit()))
    {
        return None;
    }
    Some(s.to_owned())
}

// Model strings may originate in firmware or the registry. Accept a short processor
// description, rejecting arbitrary host labels, paths, controls and bidirectional text.
fn processor(raw: &str) -> Option<String> {
    if raw.len() > 160 || raw.chars().any(char::is_control) {
        return None;
    }
    let text = raw
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace(" w/ ", " with ");
    let brand = text.split_once(" Gen ").map_or(text.as_str(), |(prefix, rest)| {
        if prefix.len() <= 4 && prefix.starts_with(|c: char| c.is_ascii_digit()) {
            rest
        } else {
            text.as_str()
        }
    });
    let known = [
        "Apple ",
        "Intel",
        "AMD ",
        "AMD-",
        "ARM",
        "Cortex-",
        "Qualcomm",
        "Snapdragon",
        "Microsoft SQ",
        "NVIDIA ",
        "Ampere ",
        "IBM ",
        "POWER",
        "SiFive ",
        "Loongson",
        "RISC-V",
        "Hygon ",
        "VIA ",
        "ZHAOXIN",
        "QEMU ",
        "Common KVM ",
    ];
    if !known.iter().any(|name| brand.starts_with(name))
        || text.contains("..")
        || !text
            .replace(" @ ", " ")
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || " .()+-®™".contains(c))
    {
        return None;
    }
    Some(text)
}

#[cfg(target_os = "macos")]
fn platform() -> (Option<String>, Option<String>) {
    use std::ffi::CStr;
    fn read(key: &CStr) -> Option<String> {
        let mut bytes = [0u8; 256];
        let mut len = bytes.len();
        // SAFETY: key is terminated. The output is writable up to len bytes. No new value is supplied.
        let rc = unsafe {
            libc::sysctlbyname(
                key.as_ptr(),
                bytes.as_mut_ptr().cast(),
                &mut len,
                std::ptr::null_mut(),
                0,
            )
        };
        if rc != 0 {
            return None;
        }
        CStr::from_bytes_with_nul(bytes.get(..len)?)
            .ok()?
            .to_str()
            .ok()
            .map(str::to_owned)
    }
    (
        read(c"kern.osproductversion").as_deref().and_then(release),
        read(c"machdep.cpu.brand_string").as_deref().and_then(processor),
    )
}

#[cfg(windows)]
fn platform() -> (Option<String>, Option<String>) {
    use windows_sys::Win32::{Foundation::ERROR_SUCCESS, System::Registry::*};
    fn read(key: &str, name: &str) -> Option<String> {
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
        let mut buf = [0u16; 161];
        let mut len = std::mem::size_of_val(&buf) as u32;
        // SAFETY: both key names are terminated. The byte capacity matches the live output buffer.
        let rc = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                wide(key).as_ptr(),
                wide(name).as_ptr(),
                RRF_RT_REG_SZ | RRF_NOEXPAND | RRF_SUBKEY_WOW6464KEY,
                std::ptr::null_mut(),
                buf.as_mut_ptr().cast(),
                &mut len,
            )
        };
        if rc != ERROR_SUCCESS || !len.is_multiple_of(2) {
            return None;
        }
        String::from_utf16(buf.get(..len as usize / 2)?.strip_suffix(&[0])?).ok()
    }
    let build = read(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "CurrentBuildNumber");
    let cpu = read(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0", "ProcessorNameString");
    (
        build.as_deref().filter(|s| !s.contains('.')).and_then(release),
        cpu.as_deref().and_then(processor),
    )
}

#[cfg(target_os = "linux")]
fn platform() -> (Option<String>, Option<String>) {
    use std::io::Read;
    fn read(path: &str, limit: u64) -> Option<String> {
        let mut data = String::new();
        std::fs::File::open(path)
            .ok()?
            .take(limit)
            .read_to_string(&mut data)
            .ok()?;
        data.truncate(data.rfind('\n')?);
        Some(data)
    }
    let kernel = read("/proc/sys/kernel/osrelease", 256);
    let cpu = read("/proc/cpuinfo", 16384);
    (
        kernel.as_deref().and_then(kernel_release),
        cpu.as_deref().and_then(cpu_info),
    )
}

#[cfg(any(target_os = "linux", test))]
fn kernel_release(s: &str) -> Option<String> {
    let numeric = s.split(['-', '+']).next()?;
    if !numeric.contains('.') {
        return None;
    }
    release(numeric)
}

#[cfg(any(target_os = "linux", test))]
fn cpu_info(s: &str) -> Option<String> {
    s.lines().find_map(|line| {
        let (key, value) = line.split_once(':')?;
        if key.trim() != "model name" {
            return None;
        }
        processor(value.trim())
    })
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn uptime() -> Option<u64> {
    // Both clocks include time asleep and are unaffected by wall clock corrections.
    #[cfg(target_os = "macos")]
    let clock = libc::CLOCK_MONOTONIC;
    #[cfg(target_os = "linux")]
    let clock = libc::CLOCK_BOOTTIME;
    let mut time = std::mem::MaybeUninit::uninit();
    // SAFETY: clock_gettime initializes the timespec on success only.
    unsafe {
        if libc::clock_gettime(clock, time.as_mut_ptr()) != 0 {
            return None;
        }
        time.assume_init().tv_sec.try_into().ok()
    }
}

#[cfg(windows)]
fn uptime() -> Option<u64> {
    // SAFETY: GetTickCount64 takes no arguments and returns milliseconds since startup.
    Some(unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount64() } / 1000)
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
fn platform() -> (Option<String>, Option<String>) {
    (None, None)
}
#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
fn uptime() -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_numeric_releases_and_builds_reach_the_page() {
        for v in ["15.4.1", "26100", "6.12.3.4"] {
            assert_eq!(release(v).as_deref(), Some(v));
        }
        assert_eq!(kernel_release("6.9.4-guest-private").as_deref(), Some("6.9.4"));
        assert_eq!(kernel_release("6.11.0+build").as_deref(), Some("6.11.0"));
        for v in ["", "6..7", "0.", "untrusted", "1234567", "10.0\nuser"] {
            assert!(release(v).is_none());
        }
    }

    #[test]
    fn processor_metadata_is_bounded_and_excludes_other_system_identifiers() {
        let sample = "processor\t: 0\nmodel name\t: 13th Gen Intel(R) Core(TM)   i7-13700H\nSerial : private";
        assert_eq!(
            cpu_info(sample).as_deref(),
            Some("13th Gen Intel(R) Core(TM) i7-13700H")
        );
        assert!(cpu_info("serial: private\nHardware: a device").is_none());
        assert_eq!(processor(" Apple M4 Pro ").as_deref(), Some("Apple M4 Pro"));
        assert_eq!(
            processor("AMD Ryzen 7 w/ Radeon").as_deref(),
            Some("AMD Ryzen 7 with Radeon")
        );
        for bad in [
            "Desktop-name",
            "Intel user@example.com",
            "AMD /private/x",
            r"Apple C:\Users",
            "Intel\u{202e}malformed",
            "Apple\0extra",
        ] {
            assert!(processor(bad).is_none());
        }
        assert!(processor(&format!("Intel {}", "x".repeat(160))).is_none());
    }

    #[test]
    fn only_a_recognised_cpu_zone_can_supply_a_temperature() {
        assert_eq!(celsius("x86_pkg_temp", "42590"), Some(43));
        assert_eq!(celsius("battery", "42590"), None);
        assert_eq!(celsius("cpu-thermal", "-1000"), None);
        assert_eq!(celsius("cpu-thermal", "2147483647"), None);
    }

    #[test]
    fn missing_measurements_stay_null() {
        let data = CareDevice {
            platform: "linux".into(),
            os_version: None,
            cpu_model: None,
            architecture: "aarch64".into(),
            logical_processors: None,
            total_memory_mib: None,
            uptime_seconds: None,
            battery_percent: None,
            thermal_pressure: None,
            cpu_celsius: None,
        };
        assert_eq!(
            serde_json::to_value(data).unwrap(),
            serde_json::json!({
                "platform":"linux", "osVersion":null, "cpuModel":null, "architecture":"aarch64",
                "logicalProcessors":null, "totalMemoryMiB":null, "uptimeSeconds":null
            })
        );
    }
}

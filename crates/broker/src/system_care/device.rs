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
    battery_present: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    battery_cycles: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    battery_condition: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    battery_capacity_percent: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    thermal_pressure: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    cpu_celsius: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    disk_health: Option<String>,
}

#[cfg(any(target_os = "macos", test))]
fn parse_diskutil_smart(output: &str) -> Option<String> {
    for line in output.lines() {
        if let Some((_, val)) = line.split_once("SMART Status:") {
            let status = val.trim();
            return match status {
                "Verified" => Some("Verified".into()),
                "Failing" => Some("Needs attention".into()),
                "Not Supported" => None,
                _ => None,
            };
        }
    }
    None
}

/// Windows and Linux tell the health of a drive only to an administrator. A drive that answers isn't
/// proof of its health, so nothing is said there.
fn disk_health() -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        static BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        super::insight::bounded(&BUSY, || {
            let out = std::process::Command::new("/usr/sbin/diskutil")
                .args(["info", "/"])
                .stdin(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .output()
                .ok()?;
            out.status
                .success()
                .then(|| parse_diskutil_smart(&String::from_utf8_lossy(&out.stdout)))
                .flatten()
        })
        .flatten()
    }
    #[cfg(not(target_os = "macos"))]
    None
}

pub(crate) fn details() -> CareDevice {
    let (os_version, cpu_model) = platform();
    let pack = battery_info();
    CareDevice {
        platform: std::env::consts::OS.into(),
        os_version,
        cpu_model,
        architecture: std::env::consts::ARCH.into(),
        logical_processors: std::thread::available_parallelism().ok().map(|n| n.get()),
        total_memory_mib: ff_jobs::memory::measured_total().filter(|n| *n <= super::MAX_BYTES),
        battery_present: pack.as_ref().map(|_| true),
        battery_percent: pack.as_ref().and_then(|b| b.percent),
        battery_cycles: pack.as_ref().and_then(|b| b.cycles).filter(|n| *n < 100_000),
        battery_condition: pack.as_ref().and_then(|b| b.condition),
        battery_capacity_percent: pack.and_then(|b| b.capacity),
        thermal_pressure: thermal_pressure(),
        cpu_celsius: cpu_temperature(),
        disk_health: disk_health(),
        uptime_seconds: uptime().filter(|n| *n <= super::MAX_BYTES),
    }
}

pub(super) struct Battery {
    pub(super) percent: Option<u8>,
    pub(super) cycles: Option<u32>,
    pub(super) condition: Option<&'static str>,
    pub(super) capacity: Option<u8>,
}

#[cfg(any(test, windows, target_os = "linux"))]
fn rated_capacity(full: u64, design: u64) -> Option<u8> {
    if full == 0 || design == 0 {
        return None;
    }
    let percent = full.checked_mul(100)?.checked_add(design / 2)? / design;
    (1..=150).contains(&percent).then_some(percent as u8)
}

#[cfg(target_os = "macos")]
use super::macos::battery_info;

#[cfg(windows)]
mod windows_battery;
#[cfg(windows)]
use windows_battery::battery_info;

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

#[cfg(any(target_os = "linux", test))]
fn battery_health(value: &str) -> Option<&'static str> {
    match value {
        "Good" => Some("Good"),
        "Overheat" => Some("Overheating"),
        "Dead" => Some("Dead"),
        "Over voltage" => Some("Over voltage"),
        "Unspecified failure" => Some("Failure"),
        "Cold" => Some("Cold"),
        "Warm" => Some("Warm"),
        "Hot" => Some("Hot"),
        "Calibration required" => Some("Calibration required"),
        _ => None,
    }
}

#[cfg(any(test, target_os = "linux"))]
fn system_pack(name: &str, scope: Option<&str>, present: Option<&str>) -> bool {
    if !matches!(present, None | Some("1")) {
        return false;
    }
    match scope {
        Some("System") => true,
        // Older built-in controllers can omit scope. Do not treat HID
        // accessories as laptop packs just because they publish a capacity.
        None | Some("Unknown") => ["BAT", "CMB"].iter().any(|base| {
            name.strip_prefix(*base)
                .is_some_and(|tail| !tail.is_empty() && tail.bytes().all(|b| b.is_ascii_digit()))
        }),
        _ => false,
    }
}

#[cfg(target_os = "linux")]
fn battery_info() -> Option<Battery> {
    let mut found = None;
    for (index, entry) in std::fs::read_dir("/sys/class/power_supply").ok()?.enumerate() {
        if index >= 32 {
            return None;
        }
        let path = entry.ok()?.path();
        let value = |key| short_value(&path, key);
        if value("type")?.as_str() != "Battery"
            || !system_pack(
                path.file_name()?.to_str()?,
                value("scope").as_deref(),
                value("present").as_deref(),
            )
        {
            continue;
        }
        // Never attach one pack's cycle count to a combined charge level.
        if found.is_some() {
            return None;
        }
        let number = |key| value(key)?.parse::<u64>().ok();
        let rated = |full, design| rated_capacity(number(full)?, number(design)?);
        found = Some(Battery {
            percent: value("capacity")
                .and_then(|n| n.parse::<u8>().ok())
                .filter(|v| *v <= 100),
            cycles: value("cycle_count").and_then(|n| n.parse().ok()),
            condition: value("health").as_deref().and_then(battery_health),
            capacity: rated("energy_full", "energy_full_design").or_else(|| rated("charge_full", "charge_full_design")),
        });
    }
    found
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
    (1000..=150000).contains(&n).then_some(n).map(|n| (n + 500) / 1000)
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
    fn battery_health_is_allowlisted_and_capacity_never_uses_charge() {
        assert_eq!(rated_capacity(41_100, 50_000), Some(82));
        assert_eq!(rated_capacity(51_100, 50_000), Some(102));
        assert_eq!(rated_capacity(2, 0), None);
        assert_eq!(rated_capacity(u64::MAX, 1), None);
        assert!(system_pack("BAT0", None, Some("1")));
        assert!(system_pack("internal", Some("System"), None));
        assert!(!system_pack("BAT0", Some("Device"), Some("1")));
        assert!(!system_pack("hid-keyboard", None, None));
        assert!(!system_pack("BAT1", None, Some("0")));
        assert_eq!(battery_health("Good"), Some("Good"));
        assert_eq!(battery_health("Unknown"), None);
        assert_eq!(battery_health("device-identifier"), None);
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
            battery_present: None,
            battery_cycles: None,
            battery_condition: None,
            battery_capacity_percent: None,
            battery_percent: None,
            thermal_pressure: None,
            cpu_celsius: None,
            disk_health: None,
        };
        assert_eq!(
            serde_json::to_value(data).unwrap(),
            serde_json::json!({
                "platform":"linux", "osVersion":null, "cpuModel":null, "architecture":"aarch64",
                "logicalProcessors":null, "totalMemoryMiB":null, "uptimeSeconds":null
            })
        );
    }

    #[test]
    fn disk_health_parser_extracts_verified_and_failing_smart_status() {
        assert_eq!(
            parse_diskutil_smart("   SMART Status:              Verified\n").as_deref(),
            Some("Verified")
        );
        assert_eq!(
            parse_diskutil_smart("   SMART Status:              Failing\n").as_deref(),
            Some("Needs attention")
        );
        assert_eq!(
            parse_diskutil_smart("   SMART Status:              Not Supported\n"),
            None
        );
    }
}

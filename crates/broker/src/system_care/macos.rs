//! Read-only measurements for System Care. These do not feed the queue's scheduling policy.

use std::ffi::{c_char, c_void, CStr};

unsafe extern "C" {
    fn mach_host_self() -> libc::host_t;
    static mach_task_self_: libc::mach_port_t;
    static vm_kernel_page_size: libc::vm_size_t;
    fn mach_port_deallocate(task: libc::mach_port_t, name: libc::mach_port_t) -> libc::kern_return_t;
}

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOServiceMatching(name: *const c_char) -> *const c_void;
    fn IOServiceGetMatchingService(port: u32, matching: *const c_void) -> u32;
    fn IORegistryEntryCreateCFProperty(
        entry: u32,
        key: *const c_void,
        allocator: *const c_void,
        options: u32,
    ) -> *const c_void;
    fn IOObjectRelease(entry: u32) -> i32;
    fn IOPSCopyPowerSourcesList(snapshot: *const c_void) -> *const c_void;
    fn IOPSGetPowerSourceDescription(snapshot: *const c_void, source: *const c_void) -> *const c_void;
    fn IOPSCopyPowerSourcesInfo() -> *const c_void;
    fn IOPSGetProvidingPowerSourceType(snapshot: *const c_void) -> *const c_void;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFStringGetCString(string: *const c_void, buffer: *mut c_char, size: isize, encoding: u32) -> u8;
    fn CFRelease(value: *const c_void);
    fn CFArrayGetCount(array: *const c_void) -> isize;
    fn CFArrayGetValueAtIndex(array: *const c_void, index: isize) -> *const c_void;
    fn CFDictionaryGetValue(dict: *const c_void, key: *const c_void) -> *const c_void;
    fn CFGetTypeID(value: *const c_void) -> usize;
    fn CFNumberGetTypeID() -> usize;
    fn CFNumberGetValue(value: *const c_void, kind: isize, output: *mut c_void) -> u8;
    fn CFEqual(left: *const c_void, right: *const c_void) -> u8;
}

/// Estimate from free and inactive pages. Free already includes speculative pages. Reclaiming
/// inactive pages may require writes, so this is neither a memory pressure reading nor a guarantee.
pub(super) fn available_mib() -> Option<u64> {
    let mut count = libc::HOST_VM_INFO64_COUNT;
    // SAFETY: all fields are integers. The count is the capacity in Mach words. Release the host
    // right even on failure. Kernel page size can differ from the calling process's page size.
    let (stats, page_size, result) = unsafe {
        let host = mach_host_self();
        let mut stats: libc::vm_statistics64 = std::mem::zeroed();
        let result = libc::host_statistics64(host, libc::HOST_VM_INFO64, (&raw mut stats).cast(), &mut count);
        mach_port_deallocate(mach_task_self_, host);
        (stats, vm_kernel_page_size, result)
    };
    // Older replies can omit later fields. The first three words are free, active and inactive.
    if result != libc::KERN_SUCCESS || count < 3 || page_size == 0 {
        return None;
    }
    let pages = u64::from(stats.free_count) + u64::from(stats.inactive_count);
    Some(pages.checked_mul(page_size as u64)? >> 20)
}

pub(super) fn battery() -> Option<bool> {
    const UTF8: u32 = 0x0800_0100;
    let mut name = [0_u8; 32];
    // SAFETY: the source string is borrowed from the snapshot. Copy it into bounded storage
    // before releasing the only owned reference, including when conversion fails.
    let copied = unsafe {
        let snapshot = IOPSCopyPowerSourcesInfo();
        if snapshot.is_null() {
            return None;
        }
        let source = IOPSGetProvidingPowerSourceType(snapshot);
        let ok =
            !source.is_null() && CFStringGetCString(source, name.as_mut_ptr().cast(), name.len() as isize, UTF8) != 0;
        CFRelease(snapshot);
        ok
    };
    if !copied {
        return None;
    }
    source_kind(CStr::from_bytes_until_nul(&name).ok()?.to_bytes())
}

fn charge_cycles() -> Option<u32> {
    use objc2::rc::Retained;
    use objc2_foundation::NSString;
    let key = NSString::from_str("CycleCount");
    // SAFETY: IOServiceGetMatchingService consumes the matching dictionary.
    // Read one numeric property only. Release each returned owned object once.
    unsafe {
        let matching = IOServiceMatching(c"AppleSmartBattery".as_ptr());
        if matching.is_null() {
            return None;
        }
        let service = IOServiceGetMatchingService(0, matching);
        if service == 0 {
            return None;
        }
        let value = IORegistryEntryCreateCFProperty(service, Retained::as_ptr(&key).cast(), std::ptr::null(), 0);
        IOObjectRelease(service);
        if value.is_null() {
            return None;
        }
        let mut count = 0i32;
        let numeric =
            CFGetTypeID(value) == CFNumberGetTypeID() && CFNumberGetValue(value, 3, (&raw mut count).cast()) != 0;
        CFRelease(value);
        (numeric && count >= 0).then_some(count as u32)
    }
}

pub(super) fn battery_info() -> Option<super::device::Battery> {
    use objc2::{rc::autoreleasepool, rc::Retained};
    use objc2_foundation::NSString;
    // SAFETY: descriptions and values remain borrowed until both owning copy
    // references are released. Read only internal battery metrics and allowlisted condition labels.
    autoreleasepool(|_| unsafe {
        let info = IOPSCopyPowerSourcesInfo();
        if info.is_null() {
            return None;
        }
        let sources = IOPSCopyPowerSourcesList(info);
        if sources.is_null() {
            CFRelease(info);
            return None;
        }
        let level = (|| {
            let count = CFArrayGetCount(sources);
            if !(1..=16).contains(&count) {
                return None;
            }
            let mut found = None;
            for index in 0..count {
                let source = CFArrayGetValueAtIndex(sources, index);
                if source.is_null() {
                    continue;
                }
                let dict = IOPSGetPowerSourceDescription(info, source);
                if dict.is_null() {
                    continue;
                }
                let field = |key: &str| CFDictionaryGetValue(dict, Retained::as_ptr(&NSString::from_str(key)).cast());
                let kind = field("Type");
                if kind.is_null() || CFEqual(kind, Retained::as_ptr(&NSString::from_str("InternalBattery")).cast()) == 0
                {
                    continue;
                }
                let number = |key: &str| {
                    let value = field(key);
                    if value.is_null() || CFGetTypeID(value) != CFNumberGetTypeID() {
                        return None;
                    }
                    let mut n = 0i32;
                    // kCFNumberSInt32Type
                    (CFNumberGetValue(value, 3, (&raw mut n).cast()) != 0).then_some(i64::from(n))
                };
                if found.is_some() {
                    return None;
                }
                let percent = number("Current Capacity")
                    .zip(number("Max Capacity"))
                    .and_then(|(current, full)| {
                        (full > 0 && (0..=full).contains(&current)).then(|| ((100 * current + full / 2) / full) as u8)
                    });
                let condition = ["BatteryHealthCondition", "BatteryHealth"].into_iter().find_map(|key| {
                    let value = field(key);
                    if value.is_null() {
                        return None;
                    }
                    [
                        "Check Battery",
                        "Permanent Battery Failure",
                        "Good",
                        "Fair",
                        "Poor",
                        "Normal",
                        "Service Recommended",
                    ]
                    .into_iter()
                    .find(|label| CFEqual(value, Retained::as_ptr(&NSString::from_str(label)).cast()) != 0)
                });
                found = Some(super::device::Battery {
                    percent,
                    condition,
                    cycles: charge_cycles(),
                    capacity: None,
                });
            }
            found
        })();
        CFRelease(sources);
        CFRelease(info);
        level
    })
}

fn source_kind(name: &[u8]) -> Option<bool> {
    match name {
        b"Battery Power" => Some(true),
        b"AC Power" => Some(false),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_confirmed_mains_source_counts_as_external_power() {
        assert_eq!(source_kind(b"AC Power"), Some(false));
        assert_eq!(source_kind(b"Battery Power"), Some(true));
        assert_eq!(source_kind(b"UPS Power"), None);
        assert_eq!(source_kind(b""), None);
    }
}

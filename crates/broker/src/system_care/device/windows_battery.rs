//! Only query local, present system batteries. Never return the interface
//! path, serial number, device name or other identifiers.
use super::{rated_capacity, Battery};
use std::{
    mem::{size_of, size_of_val},
    ptr::{null, null_mut},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};
use windows_sys::Win32::{
    Devices::DeviceAndDriverInstallation::*,
    Foundation::{CloseHandle, GetLastError, ERROR_NO_MORE_ITEMS, GENERIC_READ, INVALID_HANDLE_VALUE},
    Storage::FileSystem::{CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING},
    System::{Power::*, IO::DeviceIoControl},
};

struct Devices(HDEVINFO);
impl Drop for Devices {
    fn drop(&mut self) {
        // SAFETY: this wrapper uniquely owns a successfully created device list.
        unsafe {
            SetupDiDestroyDeviceInfoList(self.0);
        }
    }
}

fn information(set: &Devices, row: &SP_DEVICE_INTERFACE_DATA) -> Option<BATTERY_INFORMATION> {
    let mut buffer = [0u32; 1024];
    let detail = buffer.as_mut_ptr().cast::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>();
    let mut size = 0;
    // SAFETY: the aligned writable buffer holds the interface header plus
    // space for its variable length UTF-16 path. The byte limit is explicit.
    unsafe {
        (*detail).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
        if SetupDiGetDeviceInterfaceDetailW(set.0, row, detail, size_of_val(&buffer) as u32, &mut size, null_mut()) == 0
            || size < 6
            || size as usize > size_of_val(&buffer)
        {
            return None;
        }
    }
    // SAFETY: DevicePath starts immediately after a DWORD. Its bounded
    // initialized storage is live through the synchronous read-only open.
    let path = unsafe { std::slice::from_raw_parts(buffer.as_ptr().add(1).cast::<u16>(), (size as usize - 4) / 2) };
    if !path.contains(&0) {
        return None;
    }
    let mut tag = 0u32;
    let wait = 0u32;
    let mut bytes = 0;
    let mut info = BATTERY_INFORMATION::default();
    // SAFETY: use a local interface from the battery device list only. Both
    // IOCTLs use initialized inputs, writable outputs and exact byte counts.
    // The device handle is closed once after either query path.
    unsafe {
        let file = CreateFileW(
            path.as_ptr(),
            GENERIC_READ,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            null(),
            OPEN_EXISTING,
            0,
            null_mut(),
        );
        if file == INVALID_HANDLE_VALUE {
            return None;
        }
        let tagged = DeviceIoControl(
            file,
            IOCTL_BATTERY_QUERY_TAG,
            (&raw const wait).cast(),
            4,
            (&raw mut tag).cast(),
            4,
            &mut bytes,
            null_mut(),
        ) != 0
            && bytes == 4
            && tag != 0;
        let request = BATTERY_QUERY_INFORMATION {
            BatteryTag: tag,
            InformationLevel: BatteryInformation,
            AtRate: 0,
        };
        let valid = tagged
            && DeviceIoControl(
                file,
                IOCTL_BATTERY_QUERY_INFORMATION,
                (&raw const request).cast(),
                size_of_val(&request) as u32,
                (&raw mut info).cast(),
                size_of_val(&info) as u32,
                &mut bytes,
                null_mut(),
            ) != 0
            && bytes as usize == size_of_val(&info);
        CloseHandle(file);
        valid.then_some(info)
    }
}

fn inspect() -> Option<Battery> {
    // SAFETY: constant battery class, null enumerator and parent select the local device set.
    let set = unsafe {
        SetupDiGetClassDevsW(
            &GUID_DEVICE_BATTERY,
            null(),
            null_mut(),
            DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
        )
    };
    if set == -1 {
        return None;
    }
    let devices = Devices(set);
    let mut found = None;
    for index in 0..16 {
        let mut row = SP_DEVICE_INTERFACE_DATA {
            cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
            ..Default::default()
        };
        // SAFETY: the set is live and row is initialized with its exact size.
        if unsafe { SetupDiEnumDeviceInterfaces(devices.0, null(), &GUID_DEVICE_BATTERY, index, &mut row) } == 0 {
            // SAFETY: retrieve only the immediately preceding thread-local error.
            return if unsafe { GetLastError() } == ERROR_NO_MORE_ITEMS {
                found
            } else {
                None
            };
        }
        let info = information(&devices, &row)?;
        if info.Capabilities & (BATTERY_SYSTEM_BATTERY | BATTERY_IS_SHORT_TERM) != BATTERY_SYSTEM_BATTERY {
            continue;
        }
        if found.is_some() {
            return None;
        }
        let mut status = SYSTEM_POWER_STATUS::default();
        // SAFETY: the OS writes into one caller-owned SYSTEM_POWER_STATUS.
        if unsafe { GetSystemPowerStatus(&mut status) } == 0 || status.BatteryFlag & 128 != 0 {
            return None;
        }
        let capacity = if info.DesignedCapacity == BATTERY_UNKNOWN_CAPACITY
            || info.FullChargedCapacity == BATTERY_UNKNOWN_CAPACITY
            || info.Capabilities & BATTERY_CAPACITY_RELATIVE != 0
        {
            None
        } else {
            rated_capacity(u64::from(info.FullChargedCapacity), u64::from(info.DesignedCapacity))
        };
        found = Some(Battery {
            percent: (status.BatteryLifePercent <= 100).then_some(status.BatteryLifePercent),
            // Windows documents zero as an unsupported cycle counter.
            cycles: (info.CycleCount > 0).then_some(info.CycleCount),
            condition: None,
            capacity,
        });
    }
    None
}

fn laptop_charge() -> Option<Battery> {
    let mut system = SYSTEM_POWER_CAPABILITIES::default();
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: both structures are initialized writable outputs for the calls.
    // The fallback requires evidence of a laptop, never an attached UPS alone.
    if unsafe { GetPwrCapabilities(&mut system) } == 0
        || system.LidPresent == 0
        || system.SystemBatteriesPresent == 0
        || system.BatteriesAreShortTerm != 0
        || system.UpsPresent != 0
        || unsafe { GetSystemPowerStatus(&mut status) } == 0
        || status.BatteryFlag & 128 != 0
        || status.BatteryLifePercent > 100
    {
        return None;
    }
    Some(Battery {
        percent: Some(status.BatteryLifePercent),
        condition: None,
        cycles: None,
        capacity: None,
    })
}

pub(super) fn battery_info() -> Option<Battery> {
    static RUNNING: AtomicBool = AtomicBool::new(false);
    if RUNNING.swap(true, Ordering::AcqRel) {
        return None;
    }
    let (tx, rx) = mpsc::sync_channel(1);
    // A non-responsive driver must not stall device info or accumulate workers.
    if std::thread::Builder::new()
        .spawn(move || {
            let result = inspect().or_else(laptop_charge);
            RUNNING.store(false, Ordering::Release);
            let _ = tx.send(result);
        })
        .is_err()
    {
        RUNNING.store(false, Ordering::Release);
        return None;
    }
    rx.recv_timeout(Duration::from_millis(900)).ok().flatten()
}

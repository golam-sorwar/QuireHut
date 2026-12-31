//! How much may happen at the same time: processors, memory and the graphics card together.
use crate::memory;
use ff_core::{Operation, Resource};
use std::time::Duration;

/// What this computer has, and what of it is free now.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Computer {
    pub cores: usize,
    /// MiB.
    pub memory: u64,
    pub free: Option<u64>,
    /// Runs without a power supply. `None` where the system wasn't asked or has no battery.
    pub battery: Option<bool>,
}
impl Computer {
    pub fn now() -> Self {
        Self {
            cores: std::thread::available_parallelism().map_or(2, |n| n.get()),
            memory: memory::total(),
            free: memory::free(),
            battery: battery(),
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bounds {
    pub tasks: usize,
    /// Memory that tasks are expected to take together, in MiB.
    pub memory: u64,
    /// Tasks that ask for the graphics card. Its encoders take few at once.
    pub cards: usize,
}

/// `held` is the memory that running tasks are expected to take already.
pub fn bounds(r: Resource, c: &Computer, held: u64) -> Bounds {
    let (tasks, memory, cards) = match r {
        Resource::Eco => (1, c.memory / 4, 1),
        Resource::Balanced => (2.min(c.cores), c.memory / 2, 1),
        Resource::Fast => ((c.cores / 2).clamp(2, 6), c.memory * 7 / 10, 2),
        Resource::Auto if c.battery == Some(true) => return bounds(Resource::Eco, c, held),
        Resource::Auto => {
            let most = c.memory / 2;
            let memory = c.free.map_or(most, |f| most.min(held + f * 8 / 10));
            ((c.cores / 2).clamp(1, 4), memory, 1)
        }
    };
    Bounds { tasks, memory, cards }
}

/// How long a worker for viewing may wait for the next request before its memory is given back.
pub fn idle(r: Resource) -> Duration {
    Duration::from_secs(match r {
        Resource::Eco => 60,
        Resource::Auto | Resource::Balanced => 300,
        Resource::Fast => 900,
    })
}

pub fn uses_card(steps: &[Operation]) -> bool {
    steps
        .iter()
        .any(|s| matches!(s, Operation::Media { settings, .. } if settings["hardware"] == true))
}

pub fn is_video(steps: &[Operation]) -> bool {
    steps.iter().any(|s| matches!(s, Operation::Media { .. }))
}

/// Thread budget for one video task. Eco gives 2, Balanced half the cores, Fast all but one;
/// Auto on battery gives 2, otherwise half the cores. The result is divided by running video
/// tasks and clamped between 2 and 12.
pub fn video_threads(resource: Resource, cores: usize, on_battery: Option<bool>, video_tasks: usize) -> u16 {
    let base = match resource {
        Resource::Eco => 2,
        Resource::Balanced => cores / 2,
        Resource::Fast => cores.saturating_sub(1),
        Resource::Auto if on_battery == Some(true) => 2,
        Resource::Auto => cores / 2,
    };
    (base / video_tasks.max(1)).clamp(2, 12) as u16
}

#[cfg(target_os = "linux")]
fn battery() -> Option<bool> {
    let read = |p: &std::path::Path, n: &str| std::fs::read_to_string(p.join(n)).unwrap_or_default();
    let (mut mains, mut empties) = (false, None);
    for e in std::fs::read_dir("/sys/class/power_supply").ok()?.flatten() {
        let p = e.path();
        if read(&p, "type").trim() == "Battery" {
            // The battery of a mouse says nothing about the computer.
            if read(&p, "scope").trim() != "Device" {
                empties = Some(empties == Some(true) || read(&p, "status").trim() == "Discharging");
            }
        } else {
            mains |= read(&p, "online").trim() == "1";
        }
    }
    empties.map(|e| e && !mains)
}
#[cfg(windows)]
fn battery() -> Option<bool> {
    use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    // SAFETY: the structure is plain data that the call fills.
    unsafe {
        let mut s: SYSTEM_POWER_STATUS = std::mem::zeroed();
        if GetSystemPowerStatus(&mut s) == 0 {
            return None;
        }
        match s.ACLineStatus {
            0 => Some(true),
            1 => Some(false),
            _ => None,
        }
    }
}
#[cfg(not(any(target_os = "linux", windows)))]
fn battery() -> Option<bool> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn automatic_saves_a_battery_and_leaves_memory_to_others() {
        let c = Computer {
            cores: 8,
            memory: 16_000,
            free: Some(12_000),
            battery: Some(false),
        };
        let of = |r, c: &Computer| bounds(r, c, 0);
        assert_eq!(of(Resource::Eco, &c).tasks, 1);
        assert_eq!(of(Resource::Balanced, &c).tasks, 2);
        assert_eq!(
            of(Resource::Auto, &c),
            of(Resource::Auto, &Computer { battery: None, ..c })
        );
        assert!(of(Resource::Auto, &c).tasks > of(Resource::Balanced, &c).tasks);
        assert!(of(Resource::Fast, &c).memory > of(Resource::Auto, &c).memory);
        let away = Computer {
            battery: Some(true),
            ..c
        };
        assert_eq!(of(Resource::Auto, &away), of(Resource::Eco, &c));
        // Somebody who chose Performance gets it on a battery too.
        assert_eq!(of(Resource::Fast, &away), of(Resource::Fast, &c));
        let short = Computer { free: Some(500), ..c };
        assert_eq!(of(Resource::Auto, &short).memory, 400);
        assert!(idle(Resource::Eco) < idle(Resource::Fast));
        assert!(Computer::now().cores > 0);
    }

    #[test]
    fn video_threads_follow_resource_cores_and_running_tasks() {
        let vt = |r, cores, tasks| video_threads(r, cores, None, tasks);
        // Eco is always 2.
        for cores in [2, 4, 8, 16] {
            for tasks in 1..=4 {
                assert_eq!(vt(Resource::Eco, cores, tasks), 2, "eco {cores} cores {tasks} tasks");
            }
        }
        // Balanced: half cores, divided by tasks, clamped 2..12.
        assert_eq!(vt(Resource::Balanced, 2, 1), 2);
        assert_eq!(vt(Resource::Balanced, 4, 1), 2);
        assert_eq!(vt(Resource::Balanced, 8, 1), 4);
        assert_eq!(vt(Resource::Balanced, 16, 1), 8);
        assert_eq!(vt(Resource::Balanced, 8, 2), 2);
        assert_eq!(vt(Resource::Balanced, 8, 4), 2);
        assert_eq!(vt(Resource::Balanced, 16, 2), 4);
        assert_eq!(vt(Resource::Balanced, 16, 4), 2);
        // Fast: all but one, divided by tasks, clamped 2..12.
        assert_eq!(vt(Resource::Fast, 2, 1), 2);
        assert_eq!(vt(Resource::Fast, 4, 1), 3);
        assert_eq!(vt(Resource::Fast, 8, 1), 7);
        assert_eq!(vt(Resource::Fast, 16, 1), 12);
        assert_eq!(vt(Resource::Fast, 16, 2), 7);
        assert_eq!(vt(Resource::Fast, 16, 4), 3);
        assert_eq!(vt(Resource::Fast, 8, 4), 2);
        // Auto follows battery like bounds: on battery -> 2, otherwise like Balanced.
        assert_eq!(video_threads(Resource::Auto, 16, Some(true), 1), 2);
        assert_eq!(video_threads(Resource::Auto, 16, Some(false), 1), 8);
        assert_eq!(video_threads(Resource::Auto, 16, None, 1), 8);
    }
}

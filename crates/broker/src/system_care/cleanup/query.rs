//! Read-only totals for local scripts. Never start a desktop broker, open a
//! workspace, authorise a cleanup plan or print file, app or account names.
use super::{catalog, AtomicBool};
use crate::system_care::{cpu, memory, monitor, MAX_BYTES};
use serde::Serialize;
use std::{fmt, time::Duration};

/// The only observations available through the command line.
pub enum CareQuestion {
    Space,
    Speed,
    Caches,
}

#[derive(Serialize)]
#[serde(tag = "question", rename_all = "lowercase", rename_all_fields = "camelCase")]
enum Answer {
    Space {
        available_bytes: Option<u64>,
        capacity_bytes: Option<u64>,
    },
    Speed {
        cpu_percent: Option<u8>,
        #[serde(rename = "availableMemoryMiB")]
        available_memory_mib: Option<u64>,
    },
    Caches {
        caches: Totals,
        browsers: Totals,
    },
}

#[derive(Default, Serialize)]
struct Totals {
    items: Option<usize>,
    bytes: Option<u64>,
    partial: bool,
}

fn totals(browser: bool) -> Totals {
    let Ok(scan) = catalog::discover(browser, false, &AtomicBool::new(false)) else {
        return Totals {
            partial: true,
            ..Totals::default()
        };
    };
    let partial = scan.limited
        || scan
            .sources
            .iter()
            .any(|s| !matches!(s.status.as_str(), "Checked" | "Missing"));
    let mut keys = std::collections::HashSet::new();
    let mut bytes = 0u64;
    for pick in scan.picks {
        if pick.kind == catalog::Kind::Thumbnail || !keys.insert(pick.target.identity.file_key()) {
            continue;
        }
        let Some(sum) = bytes.checked_add(pick.target.identity.len).filter(|n| *n <= MAX_BYTES) else {
            return Totals {
                partial: true,
                ..Totals::default()
            };
        };
        bytes = sum;
    }
    if partial && keys.is_empty() {
        return Totals {
            partial: true,
            ..Totals::default()
        };
    }
    Totals {
        items: Some(keys.len()),
        bytes: Some(bytes),
        partial,
    }
}

/// Observations never include the paths, tokens or identities used during discovery.
pub fn care_answer(question: CareQuestion) -> impl Serialize + fmt::Display {
    match question {
        CareQuestion::Space => {
            let space = catalog::home()
                .ok()
                .and_then(|home| ff_export::disk::space(&home))
                .filter(|(free, total)| *total > 0 && free <= total && *total <= MAX_BYTES);
            Answer::Space {
                available_bytes: space.map(|s| s.0),
                capacity_bytes: space.map(|s| s.1),
            }
        }
        CareQuestion::Speed => {
            let cpu_percent = cpu::counters().and_then(|first| {
                std::thread::sleep(Duration::from_millis(400));
                monitor::load(first, cpu::counters()?)
            });
            Answer::Speed {
                cpu_percent,
                available_memory_mib: memory(&ff_jobs::profile::Computer::now()).filter(|n| *n <= MAX_BYTES),
            }
        }
        CareQuestion::Caches => Answer::Caches {
            caches: totals(false),
            browsers: totals(true),
        },
    }
}

impl fmt::Display for Answer {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        let reading =
            |number: Option<u64>, unit: &str| number.map_or_else(|| "unavailable".into(), |n| format!("{n}{unit}"));
        match self {
            Self::Space {
                available_bytes,
                capacity_bytes,
            } => write!(
                out,
                "Home drive\nAvailable {}\nCapacity {}",
                reading(*available_bytes, " bytes"),
                reading(*capacity_bytes, " bytes")
            ),
            Self::Speed {
                cpu_percent,
                available_memory_mib,
            } => write!(
                out,
                "Processor use {}\nAvailable memory {}",
                reading(cpu_percent.map(u64::from), "%"),
                reading(*available_memory_mib, " MiB")
            ),
            Self::Caches { caches, browsers } => {
                let show = |t: &Totals| {
                    format!(
                        "{}{}",
                        reading(t.bytes, " bytes"),
                        if t.partial { " (partial)" } else { "" }
                    )
                };
                write!(
                    out,
                    "Cache sizes before exclusions\nApps {}\nBrowsers {}",
                    show(caches),
                    show(browsers)
                )
            }
        }
    }
}

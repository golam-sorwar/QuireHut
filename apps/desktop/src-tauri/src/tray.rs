//! Controls beside the clock that work while the window is hidden. A system without such a place does without.
use ff_broker::{Broker, CareMonitorStatus, Event, Work};
use std::{
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tauri::{
    menu::{Menu, MenuItem, MenuItemKind, PredefinedMenuItem, Submenu, WINDOW_SUBMENU_ID},
    tray::TrayIconBuilder,
    AppHandle, Emitter, Manager, Wry,
};

/// Kept while the controls are shown.
pub struct Tray {
    menu: Menu<Wry>,
    state: MenuItem<Wry>,
    care: Submenu<Wry>,
    facts: Vec<MenuItem<Wry>>,
    pause: MenuItem<Wry>,
    stop: MenuItem<Wry>,
}

pub const OPEN_BROWSER: &str = "open-browser";

fn sync_browser_item<T>(
    ready: bool,
    current: Option<T>,
    add: impl FnOnce() -> tauri::Result<()>,
    remove: impl FnOnce(T) -> tauri::Result<()>,
) -> tauri::Result<()> {
    match (ready, current) {
        (true, None) => add(),
        (false, Some(item)) => remove(item),
        _ => Ok(()),
    }
}

/// Change both menus in place. The tray can be absent, and Linux cannot replace its menu.
pub fn refresh_browser(app: &AppHandle) {
    let handle = app.clone();
    // Read the current choice and apply it in one turn, even if two requests finish together.
    let _ = app.run_on_main_thread(move || {
        let ready = handle
            .try_state::<Arc<crate::browser_process::DesktopFeatures>>()
            .is_some_and(|state| state.browser_ready());
        let item = || MenuItem::with_id(&handle, OPEN_BROWSER, "Open Browser", true, None::<&str>);
        if let Some(MenuItemKind::Submenu(window)) = handle.menu().and_then(|menu| menu.get(WINDOW_SUBMENU_ID)) {
            let _ = sync_browser_item(
                ready,
                window.get(OPEN_BROWSER),
                || window.prepend(&item()?),
                |row| window.remove(&row),
            );
        }
        if let Some(tray) = handle.try_state::<Tray>() {
            let _ = sync_browser_item(
                ready,
                tray.menu.get(OPEN_BROWSER),
                || tray.menu.prepend(&item()?),
                |row| tray.menu.remove(&row),
            );
        }
    });
}

pub fn show(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

/// The library that draws the symbol ends the program when its own library isn't there, so that is looked at first.
#[cfg(target_os = "linux")]
fn possible() -> bool {
    [c"libayatana-appindicator3.so.1", c"libappindicator3.so.1"]
        .iter()
        // SAFETY: the name ends with a zero byte. The library stays loaded, as the symbol needs it anyway.
        .any(|n| !unsafe { libc::dlopen(n.as_ptr(), libc::RTLD_LAZY) }.is_null())
}
#[cfg(not(target_os = "linux"))]
fn possible() -> bool {
    true
}

fn words(w: Work) -> String {
    match (w.files, w.paused) {
        (0, _) => "Nothing is running".into(),
        (1, false) => "1 file to go".into(),
        (n, false) => format!("{n} files to go"),
        (1, true) => "Paused, 1 file to go".into(),
        (n, true) => format!("Paused, {n} files to go"),
    }
}

// IDs select fixed destinations. Menu labels and readings never become commands.
const CARE_ROWS: [(&str, &str); 6] = [
    ("care-status", "monitor"),
    ("care-space", "storage"),
    ("care-processor", "performance"),
    ("care-memory", "performance"),
    ("care-power", "cleanup"),
    ("care-jobs", "performance"),
];

/// Tells a click on the message of the weekly check from one on a reminder.
pub const CARE_NOTICE: i32 = 7_301;

fn open_care(app: &AppHandle, place: &str) {
    show(app);
    let _ = app.emit_to("main", "app", Event::CareOpen(place.into()));
}

/// Reminders count their own numbers up and can reach this one. Only they have a kind.
fn opens_care(action: &str, notice: Option<(i32, Option<&str>)>) -> bool {
    action == "tap" && notice == Some((CARE_NOTICE, None))
}

/// Opens the result when the person selects the message, where the system reports that.
pub fn follow_notices(app: &AppHandle) {
    use tauri_plugin_notification::NotificationExt;
    let handle = app.clone();
    let _ = app.notification().on_action(move |done| {
        if opens_care(
            done.action_id(),
            done.notification().map(|n| (n.id(), n.action_type_id())),
        ) {
            open_care(&handle, "monitor");
        }
    });
}

fn destination(id: &str) -> Option<&'static str> {
    CARE_ROWS.iter().find(|row| row.0 == id).map(|row| row.1)
}

fn build(app: &AppHandle) -> tauri::Result<Tray> {
    let item = |id: &str, text: &str, on: bool| MenuItem::with_id(app, id, text, on, None::<&str>);
    let care = Submenu::new(app, "Computer Care off", true)?;
    let mut facts = vec![];
    for (id, _) in CARE_ROWS {
        let row = item(id, "Waiting for a check", true)?;
        care.append(&row)?;
        facts.push(row);
    }
    care.append(&PredefinedMenuItem::separator(app)?)?;
    care.append(&item("care-check-now", "Check now", true)?)?;
    care.append(&item("care-open-main", "Open Computer Care", true)?)?;
    let t = Tray {
        menu: Menu::new(app)?,
        care,
        facts,
        state: item("state", &words(Work::default()), false)?,
        pause: item("pause", "Pause all work", false)?,
        stop: item("stop", "Stop all work", false)?,
    };
    let quick = item("quick-note", "Quick note", true)?;
    let reminders = item("reminders", "Notes && Reminders", true)?;
    let pins_allow = item("pins-allow-clicks", "Pinned pictures: allow clicks", true)?;
    let pins_close = item("pins-close-all", "Close all pinned pictures", true)?;
    let (open, quit) = (
        item("show", "Show QuireHut", true)?,
        item("quit", "Quit QuireHut", true)?,
    );
    let line = || PredefinedMenuItem::separator(app);
    t.menu.append_items(&[
        &t.state,
        &t.care,
        &quick,
        &reminders,
        &pins_allow,
        &pins_close,
        &open,
        &line()?,
        &t.pause,
        &t.stop,
        &line()?,
        &quit,
    ])?;
    let mut tray = TrayIconBuilder::with_id("main").menu(&t.menu).tooltip("QuireHut");
    if let Some(i) = app.default_window_icon() {
        tray = tray.icon(i.clone());
    }
    tray.on_menu_event(|app, e| {
        let b = app.state::<Arc<Broker>>().inner().clone();
        if let Some(section) = destination(e.id.as_ref()) {
            open_care(app, section);
            return;
        }
        match e.id.as_ref() {
            "care-check-now" => {
                open_care(app, "monitor");
                let app = app.clone();
                std::thread::spawn(move || {
                    b.care_check_now();
                    update(&app);
                });
            }
            "care-open-main" => open_care(app, "overview"),
            "show" => show(app),
            "quick-note" => {
                show(app);
                let _ = app.emit_to("main", "app", Event::QuickNote);
            }
            "reminders" => {
                show(app);
                let _ = app.emit_to("main", "app", Event::OpenReminders);
            }
            "pins-allow-clicks" => {
                if let Some(pins) = app.try_state::<crate::capture::pins::PinState>() {
                    pins.allow_clicks_all(app);
                }
            }
            "pins-close-all" => {
                if let Some(pins) = app.try_state::<crate::capture::pins::PinState>() {
                    pins.close_all(app);
                }
            }
            // Asked again at the moment of the choice, because the words may be a second old.
            "pause" => {
                b.pause_all(!b.work().paused);
                update(app);
            }
            "stop" => {
                b.stop_all();
                update(app);
            }
            "quit" => crate::quit(app),
            _ => {}
        }
    })
    .build(app)?;
    Ok(t)
}

fn monitoring(status: &ff_broker::CareMonitorStatus) -> &'static str {
    if status.error {
        "Computer Care needs attention"
    } else if !status.running {
        "Computer Care off"
    } else if status.low_space || status.home_low_space == Some(true) {
        "Computer Care · Low space"
    } else if status.high_cpu {
        "Computer Care · High CPU"
    } else {
        "Computer Care monitoring"
    }
}

// An older check can still carry an active warning. Never show its measurements
// as current after a clock change, a long sleep or a missed interval.
fn age(status: &CareMonitorStatus) -> Option<u64> {
    let last = status.history.first()?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_millis() as u64;
    let elapsed = now.checked_sub(last.at)?;
    (elapsed <= u64::from(status.settings.interval_minutes) * 120_000).then_some(elapsed / 60_000)
}

fn amount(bytes: u64) -> String {
    if bytes == 0 {
        return "0 B".into();
    }
    if bytes < 1 << 20 {
        return "Under 1 MiB".into();
    }
    if bytes < 1 << 30 {
        return format!("{} MiB", bytes >> 20);
    }
    format!("{:.1} GiB", bytes as f64 / (1_u64 << 30) as f64)
}

fn facts(status: &CareMonitorStatus, minutes: Option<u64>, work: Work) -> [String; 6] {
    // Turning the checks off clears the readings, so one that is here then was asked for.
    let last = status.history.first().filter(|_| minutes.is_some());
    let latest = match last.map(|row| row.reason.as_str()) {
        _ if status.error => "Review check settings".into(),
        None if !status.running => "Checks off".into(),
        None if status.history.is_empty() => "Waiting for a check".into(),
        None => "Reading out of date".into(),
        Some("quiet") => "Quiet hours".into(),
        Some("work") => "Waiting for work to finish".into(),
        Some("power") => "Waiting for external power".into(),
        Some("checked") => match minutes {
            Some(0) => "Checked just now".into(),
            Some(m) => format!("Checked {m} min ago"),
            None => "Time unknown".into(),
        },
        _ => "Not checked".into(),
    };
    let home = last.and_then(|s| s.home_free);
    let place = if home.is_some() {
        "Home drive"
    } else {
        "Temporary space"
    };
    let space = if status.settings.minimum_gib == 0 && home.is_none() {
        "Check off".into()
    } else {
        home.or_else(|| last.and_then(|s| s.free))
            .map_or_else(|| "Unavailable".into(), amount)
    };
    let cpu = if status.settings.cpu_percent == 0 {
        "Check off".into()
    } else {
        last.and_then(|s| s.cpu)
            .map_or_else(|| "Unavailable".into(), |n| format!("{n}%"))
    };
    let memory = last
        .and_then(|s| s.free_memory_mib)
        .and_then(|n| n.checked_mul(1 << 20))
        .map_or_else(|| "Unavailable".into(), amount);
    let power = match last.and_then(|s| s.on_battery) {
        Some(true) => "Battery",
        Some(false) => "External",
        None => "Unavailable",
    };
    [
        format!("Status · {latest}"),
        format!("{place} free · {space}"),
        format!("Processor · {cpu}"),
        format!("Est. available memory · {memory}"),
        format!("Power · {power}"),
        format!("QuireHut · {}", words(work)),
    ]
}

fn update(app: &AppHandle) {
    let (Some(t), Some(b)) = (app.try_state::<Tray>(), app.try_state::<Arc<Broker>>()) else {
        return;
    };
    let w = b.work();
    let status = b.care_monitor();
    let _ = t.care.set_text(monitoring(&status));
    for (row, label) in t.facts.iter().zip(facts(&status, age(&status), w)) {
        let _ = row.set_text(label);
    }
    let _ = t.state.set_text(words(w));
    let _ = t
        .pause
        .set_text(if w.paused { "Resume all work" } else { "Pause all work" });
    let _ = t.pause.set_enabled(w.files > 0);
    let _ = t.stop.set_enabled(w.files > 0);
}

/// Shows the controls and keeps their words true. Without them the window never hides.
pub fn start(app: &AppHandle) {
    if !possible() {
        return;
    }
    let Ok(t) = build(app) else { return };
    app.manage(t);
    let app = app.clone();
    std::thread::spawn(move || {
        let mut last = (Work::default(), 0, None);
        loop {
            std::thread::sleep(Duration::from_secs(1));
            let b = app.state::<Arc<Broker>>();
            let status = b.care_monitor();
            let now = (b.work(), status.revision, age(&status));
            if now != last {
                last = now;
                update(&app);
            }
        }
    });
}
/// Whether the window can be hidden and found again.
pub fn here(app: &AppHandle) -> bool {
    app.try_state::<Tray>().is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refreshing_the_browser_choice_never_duplicates_or_leaves_a_disabled_item() {
        let rows = std::cell::Cell::new(0);
        for ready in [false, true, true, false, false, true] {
            sync_browser_item(
                ready,
                (rows.get() > 0).then_some(OPEN_BROWSER),
                || {
                    rows.set(rows.get() + 1);
                    Ok(())
                },
                |id| {
                    assert_eq!(id, OPEN_BROWSER);
                    rows.set(rows.get() - 1);
                    Ok(())
                },
            )
            .unwrap();
            assert_eq!(rows.get(), i32::from(ready));
        }
    }

    #[test]
    fn system_care_reports_attention_before_normal_monitoring() {
        let mut status = ff_broker::CareMonitorStatus::default();
        assert_eq!(monitoring(&status), "Computer Care off");
        status.running = true;
        assert_eq!(monitoring(&status), "Computer Care monitoring");
        status.home_low_space = Some(true);
        assert_eq!(monitoring(&status), "Computer Care · Low space");
        status.home_low_space = None;
        status.high_cpu = true;
        assert_eq!(monitoring(&status), "Computer Care · High CPU");
        status.low_space = true;
        assert_eq!(monitoring(&status), "Computer Care · Low space");
        status.error = true;
        assert_eq!(monitoring(&status), "Computer Care needs attention");
    }

    #[test]
    fn only_known_fact_ids_open_existing_sections() {
        for (id, section) in CARE_ROWS {
            assert_eq!(destination(id), Some(section));
            assert!(matches!(section, "monitor" | "storage" | "performance" | "cleanup"));
        }
        assert_eq!(destination("pause"), None);
        assert_eq!(destination("care-remove"), None);
        assert_eq!(destination("care-status/../"), None);
    }

    #[test]
    fn warnings_and_old_measurements_do_not_invent_current_readings() {
        let mut status = CareMonitorStatus {
            running: true,
            ..Default::default()
        };
        status.history.push(Default::default());
        let sample = &mut status.history[0];
        sample.free = Some(0);
        sample.cpu = Some(47);
        sample.free_memory_mib = Some(1536);
        sample.on_battery = Some(true);
        sample.reason = "checked".into();
        let work = Work { files: 2, paused: true };
        let now = facts(&status, Some(0), work);
        assert!(now[0].contains("just now"));
        assert!(now[1].contains("0 B"));
        assert!(now[2].contains("47%"));
        assert!(now[3].contains("1.5 GiB"));
        assert!(now[4].contains("Battery"));
        assert!(now[5].contains("Paused, 2 files"));
        status.low_space = true;
        let old = facts(&status, None, work);
        assert!(old[0].contains("out of date"));
        assert!(old[1..5].iter().all(|s| s.ends_with("Unavailable")));
        assert!(old[5].contains("2 files"));
        status.settings.cpu_percent = 0;
        status.settings.minimum_gib = 0;
        let disabled = facts(&status, Some(2), work);
        assert!(disabled[1].ends_with("Check off"));
        assert!(disabled[2].ends_with("Check off"));
        assert!(age(&status).is_none(), "the reading is far too old");
        status.history[0].home_free = Some(3 << 30);
        assert_eq!(facts(&status, Some(0), work)[1], "Home drive free · 3.0 GiB");
        // While the checks are off, only a reading that was asked for can be here.
        status.running = false;
        assert!(facts(&status, Some(0), work)[0].contains("just now"));
        assert!(facts(&status, None, work)[1..5].iter().all(|s| !s.contains("GiB")));
        status.history.clear();
        assert!(facts(&status, None, work)[0].ends_with("Checks off"));
    }

    #[test]
    fn only_a_click_on_the_message_of_a_check_opens_its_result() {
        use crate::shell::{opens_reminder, REMINDER};
        let care = Some((CARE_NOTICE, None));
        assert!(opens_care("tap", care) && !opens_reminder("tap", None));
        assert!(!opens_care("tap", Some((1, None))) && !opens_care("tap", None));
        assert!(!opens_care("dismiss", care));
        // A reminder opens itself, also when it has the number of the other message.
        for id in [1, CARE_NOTICE] {
            assert!(opens_reminder("tap", Some(REMINDER)) && !opens_care("tap", Some((id, Some(REMINDER)))));
        }
        assert!(!opens_reminder("dismiss", Some(REMINDER)) && !opens_reminder("tap", Some("other")));
    }

    #[test]
    fn the_symbol_says_what_is_left() {
        let w = |files, paused| words(Work { files, paused });
        assert_eq!(w(0, false), "Nothing is running");
        assert_eq!(w(1, false), "1 file to go");
        assert_eq!(w(12, true), "Paused, 12 files to go");
    }
}

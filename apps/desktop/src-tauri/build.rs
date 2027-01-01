#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct BrowserManifest {
    linux: String,
    macos: String,
    windows: String,
}

fn main() {
    let manifest: BrowserManifest = serde_json::from_str(include_str!("../../../packaging/browser.json"))
        .expect("Invalid Browser release manifest");
    let target = std::env::var("CARGO_CFG_TARGET_OS").expect("Cargo supplies the target system");
    if target == "macos" {
        // ScreenCaptureKit starts in macOS 12.3; the app must still start on 12.0 to 12.2.
        println!("cargo:rustc-link-arg=-Wl,-weak_framework,ScreenCaptureKit");
    }
    let mode = if cfg!(feature = "project-preview") {
        assert!(
            target == "linux" || std::env::var("PROFILE").as_deref() != Ok("release"),
            "Websites open on this system in development builds only"
        );
        "live"
    } else if cfg!(feature = "browser-reader") {
        "reader"
    } else {
        "off"
    };
    let expected = match target.as_str() {
        "linux" => manifest.linux.as_str(),
        "macos" => manifest.macos.as_str(),
        "windows" => manifest.windows.as_str(),
        _ => "off",
    };
    // Public releases may only ship off or Reader Mode; live preview stays local.
    assert!(
        matches!(manifest.linux.as_str(), "off" | "reader")
            && matches!(manifest.macos.as_str(), "off" | "reader")
            && matches!(manifest.windows.as_str(), "off" | "reader"),
        "Browser release manifest only allows off or reader"
    );
    if std::env::var("PROFILE").as_deref() == Ok("release") {
        assert_eq!(mode, expected, "Browser features differ from the release manifest");
        assert!(
            std::env::var_os("CARGO_FEATURE_BROWSER_FIXTURES").is_none(),
            "Practice tabs cannot ship"
        );
    }
    println!("cargo:rustc-env=QUIREHUT_BROWSER_MODE={mode}");

    // Only these commands exist; the interface receives nothing else from the native side.
    tauri_build::try_build(
        tauri_build::Attributes::new().app_manifest(tauri_build::AppManifest::new().commands(&[
            "manage_features",
            "rewrite_offline",
            "open_browser",
            "call",
            "pixels",
            "take",
            "ready",
            "quick_key",
            "quick_note",
            "global_key",
            "global_keys_taken",
            "global_shortcut_info",
            "leave",
            "stay",
            "hide",
            "print",
            "check_update",
            "download_update",
            "cancel_update",
            "install_update",
            "capture_capabilities",
            "capture_monitors",
            "capture_state",
            "capture_sync_state",
            "capture_control",
            "capture_controller",
            "capture_window_visibility",
            "capture_native_shot",
            "overlay_open",
            "overlay_done",
            "card_act",
            "pin_open",
            "pin_act",
            "api_send",
            "api_settings",
            "api_sign_in",
            "api_confirm_local",
            "api_live",
            "quiet_start",
        ])),
    )
    .expect("application manifest");
}

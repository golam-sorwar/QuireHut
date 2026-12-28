fn main() {
    // Only these commands exist; the interface receives nothing else from the native side.
    tauri_build::try_build(
        tauri_build::Attributes::new().app_manifest(tauri_build::AppManifest::new().commands(&[
            "manage_features",
            "open_browser",
            "call",
            "pixels",
            "take",
            "ready",
            "quick_key",
            "quick_note",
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

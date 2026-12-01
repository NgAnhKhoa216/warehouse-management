fn main() {
    // Declaring the app's commands makes Tauri generate `allow-*` permissions for them,
    // so the webview can only call what the capability file grants.
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(&["rpc", "shell_status", "shell_setup_database", "shell_retry"])),
    )
    .expect("failed to run tauri-build");
}

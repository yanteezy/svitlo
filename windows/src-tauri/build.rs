fn main() {
    // Listing the app's commands generates `allow-<command>` permissions, so each window
    // (and the DTEK pages loaded for scraping) gets only the commands its capability names.
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(
        tauri_build::AppManifest::new().commands(&[
            "get_view",
            "refresh",
            "change_address",
            "regions",
            "lookup_options",
            "lookup_house_groups",
            "set_notifications",
            "set_autostart",
            "set_language",
            "fit_height",
            "quit",
            "scrape_result",
        ]),
    ))
    .expect("failed to run tauri-build");
}

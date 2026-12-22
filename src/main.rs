#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod core;
mod data;
mod platform;
mod ui;

use egui::IconData;

use crate::core::engine::log_store::LogStore;
use crate::data::storage::load_settings;
use crate::platform::acquire_single_instance;
use crate::platform::tray::generate_icon_rgba;
use crate::ui::app::ESurfingApp;

fn main() -> eframe::Result<()> {
    // Elevated helper mode: `ESurfingDialer.exe --renew-dhcp [--preferred-adapter <name>]`.
    // Must run before single-instance acquisition and never creates a window.
    if std::env::args().any(|a| a == "--renew-dhcp") {
        crate::core::network::ip_renew::run_helper_main();
    }

    let _instance_guard = match acquire_single_instance() {
        Some(g) => g,
        None => {
            // Existing instance has been signaled to bring its window to front.
            return Ok(());
        }
    };

    let start_minimized = std::env::args().any(|a| a == "--minimized" || a == "-m");
    let settings = load_settings();
    let log_store = LogStore::new(500);

    let icon_rgba = generate_icon_rgba(0, 64);
    let icon = IconData {
        rgba: icon_rgba,
        width: 64,
        height: 64,
    };

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("ESurfingDialer")
            .with_decorations(false)
            .with_inner_size([920.0, 640.0])
            .with_min_inner_size([760.0, 540.0])
            .with_icon(icon),
        centered: true,
        persist_window: false,
        ..Default::default()
    };

    eframe::run_native(
        "ESurfingDialer",
        options,
        Box::new(move |cc| {
            Ok(Box::new(ESurfingApp::new(
                cc,
                settings,
                log_store,
                start_minimized,
            )))
        }),
    )
}

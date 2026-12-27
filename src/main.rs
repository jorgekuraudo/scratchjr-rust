//! Native macOS / desktop entry point for the Rust port of ScratchJr.

use eframe::egui;
use scratchjr_rust::app::ScratchJrApp;
use scratchjr_rust::assets::locate_assets;
use scratchjr_rust::storage::AppStore;

fn main() -> eframe::Result<()> {
    let assets = match locate_assets() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("ScratchJr Rust: {e}");
            std::process::exit(1);
        }
    };
    let store = match AppStore::default_store(assets.clone()) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("ScratchJr Rust: cannot open project storage: {e}");
            std::process::exit(1);
        }
    };

    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("ScratchJr")
            .with_inner_size([1024.0, 768.0])
            .with_min_inner_size([720.0, 540.0]),
        ..Default::default()
    };

    eframe::run_native(
        "ScratchJr",
        native_options,
        Box::new(move |cc| Ok(Box::new(ScratchJrApp::new(cc, store, assets)))),
    )
}

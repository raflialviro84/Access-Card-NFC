#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(not(target_os = "android"))]
fn main() -> eframe::Result<()> {
    let _ = env_logger::try_init();

    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("KunciNFC (Pratinjau & Simulator Perangkat Keras)")
            .with_inner_size([412.0, 860.0])
            .with_min_inner_size([320.0, 560.0]),
        ..Default::default()
    };

    eframe::run_native(
        "KunciNFC",
        options,
        Box::new(|cc| Ok(Box::new(kuncinfc::ui::app::KunciNfcApp::new(cc)))),
    )
}

#[cfg(target_os = "android")]
fn main() {}

pub mod core;
pub mod hardware;
#[cfg(target_os = "android")]
pub mod jni_bridge;
pub mod ui;

#[cfg(target_os = "android")]
#[no_mangle]
pub fn android_main(app: android_activity::AndroidApp) {
    use eframe::egui;

    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Info)
            .with_tag("KunciNFC"),
    );

    if let Some(internal_dir) = app.internal_data_path() {
        let mut current_caps = hardware::HardwareCapabilities {
            nfc_supported: true,
            nfc_enabled: true,
            hce_supported: true,
            is_desktop_simulator: false,
        };
        if let Ok(rt) = hardware::global_runtime().lock() {
            if !rt.capabilities.is_desktop_simulator {
                current_caps = rt.capabilities.clone();
            }
        }
        hardware::init_runtime_storage(internal_dir, current_caps);
    }

    let options = eframe::NativeOptions {
        event_loop_builder: Some(Box::new(move |builder| {
            use winit::platform::android::EventLoopBuilderExtAndroid;
            builder.with_android_app(app);
        })),
        viewport: egui::ViewportBuilder::default().with_title("KunciNFC"),
        ..Default::default()
    };

    if let Err(err) = eframe::run_native(
        "KunciNFC",
        options,
        Box::new(|cc| Ok(Box::new(ui::app::KunciNfcApp::new(cc)))),
    ) {
        log::error!("Gagal menjalankan antarmuka KunciNFC: {}", err);
    }
}

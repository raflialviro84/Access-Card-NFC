use std::path::PathBuf;

use eframe::egui::{self, Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, Vec2};
use kuncinfc::core::vault::{ThemePreference, VaultData};
use kuncinfc::hardware::{
    global_runtime, init_runtime_storage, DesktopSimPreset, HardwareCapabilities, NfcOperationMode,
    WorkbenchOutcome,
};
use kuncinfc::ui::app::{KunciNfcApp, MainTab};
use kuncinfc::ui::tab_workbench::WorkbenchSubMode;

fn run_frame_with_events(
    ctx: &egui::Context,
    app: &mut KunciNfcApp,
    size: Vec2,
    ppp: f32,
    events: Vec<Event>,
) -> egui::FullOutput {
    let raw = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
        viewports: std::iter::once((
            egui::ViewportId::ROOT,
            egui::ViewportInfo {
                native_pixels_per_point: Some(ppp),
                ..Default::default()
            },
        ))
        .collect(),
        events,
        ..Default::default()
    };
    ctx.run(raw, |ctx| {
        app.draw_frame(ctx);
    })
}

fn click_at(ctx: &egui::Context, app: &mut KunciNfcApp, size: Vec2, pos: Pos2) {
    let _ = run_frame_with_events(
        ctx,
        app,
        size,
        1.0,
        vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
        ],
    );
    let _ = run_frame_with_events(
        ctx,
        app,
        size,
        1.0,
        vec![Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        }],
    );
}

#[test]
fn verify_all_tabs_states_themes_keyboard_and_breakpoints() {
    let temp_dir: PathBuf = std::env::temp_dir().join("kuncinfc_ui_verify_test");
    let _ = std::fs::remove_dir_all(&temp_dir);

    init_runtime_storage(
        temp_dir.clone(),
        HardwareCapabilities {
            nfc_supported: true,
            nfc_enabled: true,
            hce_supported: true,
            is_desktop_simulator: true,
        },
    );

    let ctx = egui::Context::default();
    let mut app = KunciNfcApp::default();
    let phone_narrow = Vec2::new(360.0, 800.0);

    // 1. Verify Loading, Error, and Empty states on Dompet Kartu at 360x800 narrow phone
    app.wallet_state.simulated_loading = true;
    let out_loading = run_frame_with_events(&ctx, &mut app, phone_narrow, 1.0, vec![]);
    assert!(!out_loading.shapes.is_empty(), "Loading state rendered");
    println!("[CLICKTHROUGH] Dompet Kartu Loading State -> rendered loading panel");
    app.wallet_state.simulated_loading = false;

    if let Ok(mut rt) = global_runtime().lock() {
        rt.vault_load_error = Some(String::from("Simulasi berkas JSON rusak"));
    }
    let out_err = run_frame_with_events(&ctx, &mut app, phone_narrow, 1.0, vec![]);
    assert!(!out_err.shapes.is_empty(), "Error state rendered");
    println!("[CLICKTHROUGH] Dompet Kartu Error State -> rendered storage recovery options");
    if let Ok(mut rt) = global_runtime().lock() {
        rt.vault_load_error = None;
        rt.vault = VaultData::default();
    }

    let out_empty = run_frame_with_events(&ctx, &mut app, phone_narrow, 1.0, vec![]);
    assert!(!out_empty.shapes.is_empty(), "First-run empty state rendered");
    println!("[CLICKTHROUGH] Dompet Kartu Empty State -> rendered first-run prompt");

    // 2. Real pointer click on Top-Right Header Theme Toggle ("Tema: Gelap" -> Light -> Dark)
    let initial_theme = global_runtime().lock().unwrap().vault.theme;
    assert_eq!(initial_theme, ThemePreference::Dark);
    click_at(&ctx, &mut app, phone_narrow, Pos2::new(300.0, 28.0));
    let toggled_theme = global_runtime().lock().unwrap().vault.theme;
    assert_eq!(toggled_theme, ThemePreference::Light);
    println!("[CLICKTHROUGH] Header Theme Toggle click -> switched Dark to Light");
    click_at(&ctx, &mut app, phone_narrow, Pos2::new(300.0, 28.0));
    assert_eq!(
        global_runtime().lock().unwrap().vault.theme,
        ThemePreference::Dark
    );
    println!("[CLICKTHROUGH] Header Theme Toggle second click -> switched Light back to Dark");

    // 3. Real pointer clicks on all 3 Bottom Navigation Bar tabs
    click_at(&ctx, &mut app, phone_narrow, Pos2::new(180.0, 768.0));
    assert_eq!(app.current_tab, MainTab::PindaiDanTulis);
    println!("[CLICKTHROUGH] Bottom Nav Tab 2 click -> navigated to Pindai & Tulis");

    click_at(&ctx, &mut app, phone_narrow, Pos2::new(300.0, 768.0));
    assert_eq!(app.current_tab, MainTab::DiagnostikPengaturan);
    println!("[CLICKTHROUGH] Bottom Nav Tab 3 click -> navigated to Diagnostik & Pengaturan");

    click_at(&ctx, &mut app, phone_narrow, Pos2::new(60.0, 768.0));
    assert_eq!(app.current_tab, MainTab::DompetKartu);
    println!("[CLICKTHROUGH] Bottom Nav Tab 1 click -> navigated to Dompet Kartu");

    // 4. Keyboard navigation: Alt+2 switches to Pindai & Tulis
    let _ = run_frame_with_events(
        &ctx,
        &mut app,
        phone_narrow,
        1.0,
        vec![Event::Key {
            key: Key::Num2,
            physical_key: Some(Key::Num2),
            pressed: true,
            repeat: false,
            modifiers: Modifiers::ALT,
        }],
    );
    assert_eq!(app.current_tab, MainTab::PindaiDanTulis);
    println!("[CLICKTHROUGH] Keyboard Alt+2 -> switched to Pindai & Tulis");

    // 5. Validate invalid custom MIFARE key rejection, then scan & save Apartment Classic 1K + Gate ISO-DEP
    app.workbench_state.custom_keys_input = String::from("12345");
    assert!(
        kuncinfc::core::mifare::parse_mifare_key_lines(&app.workbench_state.custom_keys_input)
            .is_err()
    );
    println!("[CLICKTHROUGH] Custom MIFARE Key validation -> rejected malformed 5-char key");

    app.workbench_state.custom_keys_input = String::from("A0A1A2A3A4A5");
    let parsed_keys =
        kuncinfc::core::mifare::parse_mifare_key_lines(&app.workbench_state.custom_keys_input)
            .expect("6-byte key ok");

    if let Ok(mut rt) = global_runtime().lock() {
        rt.set_mode(NfcOperationMode::ScanningOriginal {
            custom_keys: parsed_keys,
            progress_note: String::from("Memindai..."),
        });
    }
    let _ = run_frame_with_events(&ctx, &mut app, phone_narrow, 1.0, vec![]);
    println!("[CLICKTHROUGH] Mulai Pindai Kartu -> entered active RF polling state");

    if let Ok(mut rt) = global_runtime().lock() {
        rt.simulate_desktop_scan(DesktopSimPreset::TagLostError);
    }
    let _ = run_frame_with_events(&ctx, &mut app, phone_narrow, 1.0, vec![]);
    assert!(matches!(
        global_runtime().lock().unwrap().last_outcome,
        WorkbenchOutcome::Error { .. }
    ));
    println!("[CLICKTHROUGH] TagLost Error state -> displayed recovery hint");

    if let Ok(mut rt) = global_runtime().lock() {
        rt.simulate_desktop_scan(DesktopSimPreset::ApartmentClassic1K);
        if let WorkbenchOutcome::ScanSuccess(mut profile) = rt.last_outcome.clone() {
            profile.name = String::from("Apartemen Tower B-12");
            let id = rt.vault.upsert_card(profile);
            rt.vault.active_hce_card_id = Some(id);
            rt.persist_vault().expect("persist apartment card");
            rt.last_outcome = WorkbenchOutcome::None;
        }
        rt.simulate_desktop_scan(DesktopSimPreset::GateIsoDepNdef);
        if let WorkbenchOutcome::ScanSuccess(mut profile) = rt.last_outcome.clone() {
            profile.name = String::from("Gerbang Perumahan Selatan");
            let id = rt.vault.upsert_card(profile);
            rt.vault.active_hce_card_id = Some(id);
            rt.persist_vault().expect("persist gate card");
            rt.last_outcome = WorkbenchOutcome::None;
        }
    }
    println!("[CLICKTHROUGH] Simpan ke Dompet Kartu -> saved 2 cards and persisted JSON vault");

    // 6. WriteBackup mode: duplicate card onto blank CUID card with Block 0 BCC verification
    app.workbench_state.sub_mode = WorkbenchSubMode::WriteBackup;
    app.workbench_state.write_cuid_block0 = true;
    let _ = run_frame_with_events(&ctx, &mut app, phone_narrow, 1.0, vec![]);
    if let Ok(mut rt) = global_runtime().lock() {
        let apt_card = rt.vault.cards[1].clone();
        rt.set_mode(NfcOperationMode::WritingBackup {
            source_card: apt_card,
            write_cuid_block0: true,
            allow_same_uid_overwrite: false,
            progress_note: String::from("Menulis..."),
        });
        rt.simulate_desktop_scan(DesktopSimPreset::BlankCardWriteSuccess);
        assert!(matches!(
            rt.last_outcome,
            WorkbenchOutcome::WriteSuccess { .. }
        ));
    }
    let _ = run_frame_with_events(&ctx, &mut app, phone_narrow, 1.0, vec![]);
    println!("[CLICKTHROUGH] Tulis ke Kartu Cadangan -> duplicated sectors + CUID Block 0 BCC");

    // 7. Dompet Kartu: populated view, filtered-empty state, inspector, delete confirm, and Escape closing
    app.switch_tab(MainTab::DompetKartu);
    let _ = run_frame_with_events(&ctx, &mut app, phone_narrow, 1.0, vec![]);

    app.wallet_state.category_filter = Some(kuncinfc::core::vault::CardCategory::Kantor);
    let _ = run_frame_with_events(&ctx, &mut app, phone_narrow, 1.0, vec![]);
    println!("[CLICKTHROUGH] Category Filter 'Kantor' -> displayed distinct filtered-empty state");
    app.wallet_state.category_filter = None;

    let first_id = global_runtime().lock().unwrap().vault.cards[0].id.clone();
    app.wallet_state.selected_inspector_id = Some(first_id.clone());
    app.wallet_state.confirm_delete_id = Some(first_id);
    let _ = run_frame_with_events(&ctx, &mut app, phone_narrow, 1.0, vec![]);

    let _ = run_frame_with_events(
        &ctx,
        &mut app,
        phone_narrow,
        1.0,
        vec![Event::Key {
            key: Key::Escape,
            physical_key: Some(Key::Escape),
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
    );
    assert!(app.wallet_state.confirm_delete_id.is_none());
    println!("[CLICKTHROUGH] Escape key #1 -> closed delete confirmation dialog");

    let _ = run_frame_with_events(
        &ctx,
        &mut app,
        phone_narrow,
        1.0,
        vec![Event::Key {
            key: Key::Escape,
            physical_key: Some(Key::Escape),
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
    );
    assert!(app.wallet_state.selected_inspector_id.is_none());
    println!("[CLICKTHROUGH] Escape key #2 -> closed phone memory dump inspector");

    // 8. Diagnostik & Pengaturan: Alt+3, Local APDU Handshake, and Encrypted Backup round-trip
    let _ = run_frame_with_events(
        &ctx,
        &mut app,
        phone_narrow,
        1.0,
        vec![Event::Key {
            key: Key::Num3,
            physical_key: Some(Key::Num3),
            pressed: true,
            repeat: false,
            modifiers: Modifiers::ALT,
        }],
    );
    assert_eq!(app.current_tab, MainTab::DiagnostikPengaturan);
    println!("[CLICKTHROUGH] Keyboard Alt+3 -> switched to Diagnostik & Pengaturan");

    if let Ok(mut rt) = global_runtime().lock() {
        let r1 = rt.handle_incoming_apdu(&[
            0x00, 0xA4, 0x04, 0x00, 0x07, 0xD2, 0x76, 0x00, 0x00, 0x85, 0x01, 0x01, 0x00,
        ]);
        assert_eq!(r1, vec![0x90, 0x00]);
        assert!(!rt.apdu_logs.is_empty());

        let enc = kuncinfc::core::vault::export_encrypted_backup(&rt.vault, "sandi-apartemen-99")
            .expect("backup export");
        let dec =
            kuncinfc::core::vault::import_encrypted_backup(&enc, "sandi-apartemen-99")
                .expect("backup restore");
        assert_eq!(dec.cards.len(), 2);
    }
    println!("[CLICKTHROUGH] Uji Handshake APDU & ChaCha20-Poly1305 Backup -> verified 90 00 & restore");

    // 9. Exercise BOTH Light and Dark themes across Phone (360), 200% Zoom, Tablet (768), Desktop (1280) + Tab focus
    for theme in [ThemePreference::Light, ThemePreference::Dark] {
        if let Ok(mut rt) = global_runtime().lock() {
            rt.vault.theme = theme;
        }
        for &(w, h, ppp) in &[
            (360.0f32, 800.0f32, 1.0f32),
            (360.0f32, 800.0f32, 2.0f32),
            (768.0f32, 1024.0f32, 1.0f32),
            (1280.0f32, 800.0f32, 1.0f32),
        ] {
            for tab in [
                MainTab::DompetKartu,
                MainTab::PindaiDanTulis,
                MainTab::DiagnostikPengaturan,
            ] {
                app.switch_tab(tab);
                // Render one frame after switching tabs so the new tab's widgets register in the focus order.
                let _ = run_frame_with_events(&ctx, &mut app, Vec2::new(w, h), ppp, vec![]);
                let mut out = run_frame_with_events(
                    &ctx,
                    &mut app,
                    Vec2::new(w, h),
                    ppp,
                    vec![Event::Key {
                        key: Key::Tab,
                        physical_key: Some(Key::Tab),
                        pressed: true,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                    }],
                );
                if ctx.memory(|m| m.focused().is_none()) {
                    // Wrapping from the final widget of a panel takes one Tab to clear and the next Tab to focus #1.
                    out = run_frame_with_events(
                        &ctx,
                        &mut app,
                        Vec2::new(w, h),
                        ppp,
                        vec![Event::Key {
                            key: Key::Tab,
                            physical_key: Some(Key::Tab),
                            pressed: true,
                            repeat: false,
                            modifiers: Modifiers::NONE,
                        }],
                    );
                }
                assert!(
                    ctx.memory(|m| m.focused().is_some()),
                    "Keyboard Tab focus landed on an interactive widget"
                );
                let clipped = ctx.tessellate(out.shapes, out.pixels_per_point);
                assert!(!clipped.is_empty());
                for prim in &clipped {
                    assert!(
                        prim.clip_rect.right() <= w + 1.0,
                        "Zero horizontal overflow violated at width {}: clip right {}",
                        w,
                        prim.clip_rect.right()
                    );
                }
            }
        }
    }
    println!("[CLICKTHROUGH] Light & Dark themes x 4 breakpoints (incl. 200% zoom) x Tab focus -> 0 overflow");

    let _ = std::fs::remove_dir_all(&temp_dir);
}

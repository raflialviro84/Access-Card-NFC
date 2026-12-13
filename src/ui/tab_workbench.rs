use eframe::egui::{self, FontFamily, FontId, RichText, Rounding, Stroke, Ui};

use crate::core::hex_util::format_uid;
use crate::core::mifare::parse_mifare_key_lines;
use crate::core::vault::AccessCardProfile;
use crate::hardware::{
    global_runtime, DesktopSimPreset, NfcOperationMode, WorkbenchOutcome,
};
use crate::ui::tab_wallet::CardCategoryOption;
use crate::ui::theme::HardwarePalette;
use crate::ui::widgets::{
    paint_focus_ring_if_focused, primary_copper_button, secondary_action_button,
    state_notice_panel, tech_tag,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WorkbenchSubMode {
    #[default]
    ReadOriginal,
    WriteBackup,
}

#[derive(Debug, Default)]
pub struct WorkbenchViewState {
    pub sub_mode: WorkbenchSubMode,
    pub custom_keys_input: String,
    pub key_parse_error: Option<String>,

    // Draft fields when a scan succeeds before saving to vault
    pub draft_loaded_uid: Option<Vec<u8>>,
    pub draft_name: String,
    pub draft_location: String,
    pub draft_category: CardCategoryOption,
    pub make_active_on_save: bool,
    pub save_feedback: Option<String>,

    // Write backup settings
    pub selected_source_card_id: Option<String>,
    pub write_cuid_block0: bool,
    pub allow_same_uid_overwrite: bool,
}

pub fn render_workbench_tab(
    ui: &mut Ui,
    pal: &HardwarePalette,
    state: &mut WorkbenchViewState,
) -> bool {
    let mut jump_to_wallet = false;

    let (caps, active_mode, outcome, saved_cards) = {
        let Ok(rt) = global_runtime().lock() else {
            return false;
        };
        (
            rt.capabilities.clone(),
            rt.mode.clone(),
            rt.last_outcome.clone(),
            rt.vault.cards.clone(),
        )
    };

    // Hardware readiness warning on real Android device if NFC is missing or turned off
    if !caps.is_desktop_simulator {
        if !caps.nfc_supported {
            state_notice_panel(
                ui,
                pal,
                "PERANGKAT KERAS NFC TIDAK TERSEDIA",
                "Ponsel ini tidak memiliki modul NFC",
                "Pemindaian kartu fisik, penulisan kartu cadangan, dan HCE memerlukan perangkat Android dengan chip NFC aktif.",
                pal.status_err,
                None,
            );
            ui.add_space(10.0);
        } else if !caps.nfc_enabled {
            state_notice_panel(
                ui,
                pal,
                "NFC NONAKTIF",
                "Adaptor NFC ponsel sedang dimatikan",
                "Aktifkan NFC melalui panel Pengaturan Cepat Android terlebih dahulu sebelum memindai atau menulis kartu.",
                pal.status_warn,
                None,
            );
            ui.add_space(10.0);
        }
    }

    // Sub-mode switcher: Baca Kartu Asli vs Tulis ke Kartu Cadangan
    ui.horizontal_wrapped(|ui| {
        let read_sel = state.sub_mode == WorkbenchSubMode::ReadOriginal;
        if mode_switch_btn(ui, pal, "Baca Kartu Asli", read_sel) {
            state.sub_mode = WorkbenchSubMode::ReadOriginal;
            if let Ok(mut rt) = global_runtime().lock() {
                rt.set_mode(NfcOperationMode::IdleHce);
            }
        }
        if mode_switch_btn(ui, pal, "Tulis ke Kartu Cadangan", !read_sel) {
            state.sub_mode = WorkbenchSubMode::WriteBackup;
            if let Ok(mut rt) = global_runtime().lock() {
                rt.set_mode(NfcOperationMode::IdleHce);
            }
        }
    });

    ui.add_space(12.0);

    // Active RF Polling / Loading State (R-27)
    match &active_mode {
        NfcOperationMode::ScanningOriginal { progress_note, .. } => {
            if state_notice_panel(
                ui,
                pal,
                "PEMINDAIAN RF AKTIF",
                "Tempelkan kartu asli pada bagian belakang ponsel",
                &format!(
                    "{} Tahan posisi kartu tetap rata selama 2 sampai 3 detik hingga seluruh sektor selesai dibaca.",
                    progress_note
                ),
                pal.accent_copper,
                Some("Batalkan Pemindaian"),
            ) {
                if let Ok(mut rt) = global_runtime().lock() {
                    rt.set_mode(NfcOperationMode::IdleHce);
                }
            }
            if caps.is_desktop_simulator {
                ui.add_space(10.0);
                render_desktop_simulator_bar(ui, pal, true);
            }
            return false;
        }
        NfcOperationMode::WritingBackup {
            source_card,
            progress_note,
            ..
        } => {
            if state_notice_panel(
                ui,
                pal,
                "PENULISAN RF AKTIF",
                &format!("Siap menulis profil '{}' ke kartu kosong", source_card.name),
                &format!(
                    "{} Tempelkan kartu cadangan kosong (CUID/Gen2 atau NTAG) dan jangan lepaskan sebelum selesai.",
                    progress_note
                ),
                pal.accent_copper,
                Some("Batalkan Penulisan"),
            ) {
                if let Ok(mut rt) = global_runtime().lock() {
                    rt.set_mode(NfcOperationMode::IdleHce);
                }
            }
            if caps.is_desktop_simulator {
                ui.add_space(10.0);
                render_desktop_simulator_bar(ui, pal, false);
            }
            return false;
        }
        NfcOperationMode::IdleHce => {}
    }

    // Outcome Error State (R-27)
    if let WorkbenchOutcome::Error {
        title,
        detail,
        recovery_hint,
    } = &outcome
    {
        if state_notice_panel(
            ui,
            pal,
            "OPERASI NFC GAGAL",
            title,
            &format!("{} Saran tindakan: {}", detail, recovery_hint),
            pal.status_err,
            Some("Tutup Pesan & Coba Lagi"),
        ) {
            if let Ok(mut rt) = global_runtime().lock() {
                rt.last_outcome = WorkbenchOutcome::None;
            }
        }
        ui.add_space(12.0);
    }

    match state.sub_mode {
        WorkbenchSubMode::ReadOriginal => {
            if render_read_original_panel(ui, pal, state, &outcome, caps.is_desktop_simulator) {
                jump_to_wallet = true;
            }
        }
        WorkbenchSubMode::WriteBackup => {
            render_write_backup_panel(ui, pal, state, &saved_cards, &outcome);
        }
    }

    jump_to_wallet
}

fn mode_switch_btn(ui: &mut Ui, pal: &HardwarePalette, label: &str, selected: bool) -> bool {
    let fill = if selected {
        pal.accent_copper
    } else {
        pal.bg_surface
    };
    let fg = if selected {
        pal.text_on_accent
    } else {
        pal.text_primary
    };
    let btn = egui::Button::new(RichText::new(label).color(fg).strong().size(14.5))
        .fill(fill)
        .stroke(Stroke::new(
            1.5_f32,
            if selected {
                pal.accent_copper
            } else {
                pal.border_strong
            },
        ))
        .rounding(Rounding::same(6.0))
        .min_size(egui::vec2(150.0, 48.0));
    let resp = ui.add(btn);
    paint_focus_ring_if_focused(ui, &resp, pal, 6);
    resp.clicked()
}

fn render_read_original_panel(
    ui: &mut Ui,
    pal: &HardwarePalette,
    state: &mut WorkbenchViewState,
    outcome: &WorkbenchOutcome,
    is_desktop_sim: bool,
) -> bool {
    let mut saved_and_jump = false;

    if let WorkbenchOutcome::ScanSuccess(scanned) = outcome {
        if state.draft_loaded_uid.as_ref() != Some(&scanned.uid) {
            state.draft_loaded_uid = Some(scanned.uid.clone());
            state.draft_name = scanned.name.clone();
            state.draft_location = scanned.location_note.clone();
            state.draft_category = CardCategoryOption::from_cat(scanned.category);
            state.make_active_on_save = true;
            state.save_feedback = None;
        }

        egui::Frame::none()
            .fill(pal.bg_surface)
            .stroke(Stroke::new(1.8_f32, pal.status_ok))
            .rounding(Rounding::same(12.0))
            .inner_margin(egui::Margin::same(16.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                tech_tag(ui, pal, "[HASIL PINDAI] Kartu Berhasil Dibaca", pal.status_ok);
                ui.add_space(6.0);
                ui.label(
                    RichText::new(format!("UID: {}", format_uid(&scanned.uid)))
                        .font(FontId::new(17.0, FontFamily::Monospace))
                        .strong()
                        .color(pal.text_primary),
                );
                ui.label(
                    RichText::new(format!(
                        "Tipe Chip: {}  |  Data: {}",
                        scanned.family.label(),
                        scanned.memory_summary()
                    ))
                    .size(13.5)
                    .color(pal.text_secondary),
                );

                let cap = scanned.emulation_capability();
                ui.add_space(6.0);
                ui.label(
                    RichText::new(cap.explanation())
                        .size(13.0)
                        .color(pal.text_secondary),
                );

                ui.add_space(10.0);
                ui.label("Beri Nama Kartu:");
                ui.add(
                    egui::TextEdit::singleline(&mut state.draft_name)
                        .hint_text("Contoh: Akses Lift Apartemen Tower B")
                        .desired_width(f32::INFINITY),
                );

                ui.add_space(6.0);
                ui.label("Catatan Pintu / Gerbang:");
                ui.add(
                    egui::TextEdit::singleline(&mut state.draft_location)
                        .hint_text("Contoh: Gerbang Selatan & Lobi")
                        .desired_width(f32::INFINITY),
                );

                ui.add_space(6.0);
                ui.label("Kategori:");
                ui.horizontal_wrapped(|ui| {
                    for (opt, lbl) in [
                        (CardCategoryOption::Apartemen, "Apartemen"),
                        (CardCategoryOption::GerbangPerumahan, "Gerbang Perumahan"),
                        (CardCategoryOption::Kantor, "Kantor"),
                        (CardCategoryOption::Lainnya, "Lainnya"),
                    ] {
                        let sel = state.draft_category == opt;
                        if mode_switch_btn(ui, pal, lbl, sel) {
                            state.draft_category = opt;
                        }
                    }
                });

                ui.add_space(6.0);
                ui.checkbox(
                    &mut state.make_active_on_save,
                    "Langsung jadikan kartu HCE aktif di ponsel setelah disimpan",
                );

                if let Some(err) = &state.save_feedback {
                    ui.add_space(4.0);
                    ui.label(RichText::new(err).color(pal.status_err).strong());
                }

                ui.add_space(10.0);
                ui.horizontal_wrapped(|ui| {
                    if primary_copper_button(ui, pal, "Simpan ke Dompet Kartu").clicked() {
                        let clean = state.draft_name.trim().to_string();
                        if clean.is_empty() {
                            state.save_feedback =
                                Some(String::from("Masukkan nama kartu terlebih dahulu."));
                        } else {
                            let mut card_to_save = scanned.clone();
                            card_to_save.name = clean;
                            card_to_save.location_note = state.draft_location.trim().to_string();
                            card_to_save.category = state.draft_category.to_cat();

                            if let Ok(mut rt) = global_runtime().lock() {
                                let saved_id = rt.vault.upsert_card(card_to_save);
                                if state.make_active_on_save {
                                    rt.vault.active_hce_card_id = Some(saved_id);
                                }
                                match rt.persist_vault() {
                                    Ok(()) => {
                                        rt.last_outcome = WorkbenchOutcome::None;
                                        state.draft_loaded_uid = None;
                                        saved_and_jump = true;
                                    }
                                    Err(e) => {
                                        state.save_feedback = Some(e);
                                    }
                                }
                            }
                        }
                    }

                    if secondary_action_button(ui, pal, "Buang & Pindai Ulang").clicked() {
                        if let Ok(mut rt) = global_runtime().lock() {
                            rt.last_outcome = WorkbenchOutcome::None;
                        }
                        state.draft_loaded_uid = None;
                    }
                });
            });
        return saved_and_jump;
    }

    // Default Read Workbench setup card
    egui::Frame::none()
        .fill(pal.bg_surface)
        .stroke(Stroke::new(1.3_f32, pal.border_strong))
        .rounding(Rounding::same(8.0))
        .inner_margin(egui::Margin::same(16.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new("Salin Data Kartu Akses Asli ke Ponsel")
                    .size(17.5)
                    .strong()
                    .color(pal.text_primary),
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new(
                    "KunciNFC akan membaca UID, parameter RF (ATQA/SAK), rekaman NDEF, halaman MIFARE Ultralight/NTAG, profil ISO-DEP, serta sektor MIFARE Classic menggunakan kamus kunci publik standar dan kunci kustom Anda.",
                )
                .size(13.5)
                .color(pal.text_secondary),
            );

            ui.add_space(10.0);
            ui.label(
                RichText::new("Kunci Sektor MIFARE Tambahan Opsional (6 byte hex per baris):")
                    .size(13.5)
                    .strong()
                    .color(pal.text_primary),
            );
            ui.add(
                egui::TextEdit::multiline(&mut state.custom_keys_input)
                    .hint_text("Contoh:\nA0A1A2A3A4A5\nD3F7D3F7D3F7")
                    .desired_rows(3)
                    .font(FontId::new(13.0, FontFamily::Monospace))
                    .desired_width(f32::INFINITY),
            );

            if let Some(k_err) = &state.key_parse_error {
                ui.add_space(4.0);
                ui.label(RichText::new(k_err).color(pal.status_err).strong());
            }

            ui.add_space(12.0);
            if primary_copper_button(ui, pal, "Mulai Pindai Kartu").clicked() {
                match parse_mifare_key_lines(&state.custom_keys_input) {
                    Ok(keys) => {
                        state.key_parse_error = None;
                        if let Ok(mut rt) = global_runtime().lock() {
                            rt.last_outcome = WorkbenchOutcome::None;
                            rt.set_mode(NfcOperationMode::ScanningOriginal {
                                custom_keys: keys,
                                progress_note: String::from(
                                    "Menunggu kartu terdeteksi medan NFC ponsel...",
                                ),
                            });
                        }
                    }
                    Err(e) => {
                        state.key_parse_error = Some(e);
                    }
                }
            }

            if is_desktop_sim {
                ui.add_space(12.0);
                ui.label(
                    RichText::new(
                        "[SIMULATOR DESKTOP] Tekan Mulai Pindai Kartu untuk menampilkan tombol simulasi tempel kartu apartemen/gerbang.",
                    )
                    .size(12.5)
                    .color(pal.text_secondary),
                );
            }
        });

    saved_and_jump
}

fn render_write_backup_panel(
    ui: &mut Ui,
    pal: &HardwarePalette,
    state: &mut WorkbenchViewState,
    saved_cards: &[AccessCardProfile],
    outcome: &WorkbenchOutcome,
) {
    if let WorkbenchOutcome::WriteSuccess {
        target_uid,
        summary,
    } = outcome
    {
        if state_notice_panel(
            ui,
            pal,
            "[DUPLIKAT BERHASIL]",
            "Kartu Cadangan Fisik Selesai Ditulis",
            &format!("UID Kartu Cadangan: {} | {}", format_uid(target_uid), summary),
            pal.status_ok,
            Some("Selesai"),
        ) {
            if let Ok(mut rt) = global_runtime().lock() {
                rt.last_outcome = WorkbenchOutcome::None;
            }
        }
        ui.add_space(12.0);
    }

    // Empty state when no cards exist in vault to clone from (R-27)
    if saved_cards.is_empty() {
        if state_notice_panel(
            ui,
            pal,
            "BELUM ADA KARTU SUMBER",
            "Simpan minimal satu kartu asli terlebih dahulu",
            "Anda belum memiliki data kartu tersimpan untuk digandakan ke kartu fisik kosong. Pindai kartu asli Anda pada mode Baca Kartu Asli.",
            pal.border_strong,
            Some("Pindah ke Baca Kartu Asli"),
        ) {
            state.sub_mode = WorkbenchSubMode::ReadOriginal;
        }
        return;
    }

    if state
        .selected_source_card_id
        .as_ref()
        .is_none_or(|id| !saved_cards.iter().any(|c| &c.id == id))
    {
        state.selected_source_card_id = saved_cards.first().map(|c| c.id.clone());
    }

    egui::Frame::none()
        .fill(pal.bg_surface)
        .stroke(Stroke::new(1.3_f32, pal.border_strong))
        .rounding(Rounding::same(8.0))
        .inner_margin(egui::Margin::same(16.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new("Tulis Salinan ke Kartu / Stiker Cadangan Kosong")
                    .size(17.5)
                    .strong()
                    .color(pal.text_primary),
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new(
                    "Pilih kartu sumber dari brankas, lalu tempelkan kartu kosong yang sesuai (kartu CUID Gen2 13.56 MHz untuk MIFARE Classic 1K, atau kartu/stiker NTAG21x untuk NDEF/Ultralight).",
                )
                .size(13.5)
                .color(pal.text_secondary),
            );

            ui.add_space(10.0);
            ui.label(RichText::new("Pilih Kartu Sumber:").strong());
            for card in saved_cards {
                let is_sel = state.selected_source_card_id.as_deref() == Some(&card.id);
                let label = format!(
                    "{}  (UID: {} | {})",
                    card.name,
                    format_uid(&card.uid),
                    card.family.label()
                );
                if mode_switch_btn(ui, pal, &label, is_sel) {
                    state.selected_source_card_id = Some(card.id.clone());
                }
            }

            let selected_card = state
                .selected_source_card_id
                .as_ref()
                .and_then(|id| saved_cards.iter().find(|c| &c.id == id));

            if let Some(src) = selected_card {
                ui.add_space(10.0);
                if src.uid.len() == 4 && src.mifare_classic.is_some() {
                    ui.checkbox(
                        &mut state.write_cuid_block0,
                        "Salin UID 4-byte ke Blok 0 (khusus kartu kosong CUID / Gen2; checksum BCC dihitung otomatis)",
                    );
                }
                ui.checkbox(
                    &mut state.allow_same_uid_overwrite,
                    "Izinkan menimpa kartu tujuan meskipun UID-nya sudah sama dengan kartu sumber",
                );

                ui.add_space(12.0);
                if primary_copper_button(ui, pal, "Mulai Tulis ke Kartu Kosong").clicked() {
                    let src_clone = src.clone();
                    let b0 = state.write_cuid_block0;
                    let allow_same = state.allow_same_uid_overwrite;
                    if let Ok(mut rt) = global_runtime().lock() {
                        rt.last_outcome = WorkbenchOutcome::None;
                        rt.set_mode(NfcOperationMode::WritingBackup {
                            source_card: src_clone,
                            write_cuid_block0: b0,
                            allow_same_uid_overwrite: allow_same,
                            progress_note: String::from(
                                "Menunggu kartu cadangan kosong ditempelkan...",
                            ),
                        });
                    }
                }
            }
        });
}

fn render_desktop_simulator_bar(ui: &mut Ui, pal: &HardwarePalette, is_scanning: bool) {
    egui::Frame::none()
        .fill(pal.bg_recessed)
        .stroke(Stroke::new(1.2_f32, pal.border_strong))
        .rounding(Rounding::same(6.0))
        .inner_margin(egui::Margin::same(12.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new("[SIMULATOR DESKTOP] Uji Peristiwa Perangkat Keras NFC:")
                    .size(13.0)
                    .strong()
                    .color(pal.text_primary),
            );
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                if is_scanning {
                    if secondary_action_button(ui, pal, "Simulasi Kartu Apartemen Classic 1K")
                        .clicked()
                    {
                        if let Ok(mut rt) = global_runtime().lock() {
                            rt.simulate_desktop_scan(DesktopSimPreset::ApartmentClassic1K);
                        }
                    }
                    if secondary_action_button(ui, pal, "Simulasi Kartu Gerbang ISO-DEP/NDEF")
                        .clicked()
                    {
                        if let Ok(mut rt) = global_runtime().lock() {
                            rt.simulate_desktop_scan(DesktopSimPreset::GateIsoDepNdef);
                        }
                    }
                } else if secondary_action_button(ui, pal, "Simulasi Tempel Kartu CUID Kosong")
                    .clicked()
                {
                    if let Ok(mut rt) = global_runtime().lock() {
                        rt.simulate_desktop_scan(DesktopSimPreset::BlankCardWriteSuccess);
                    }
                }

                if secondary_action_button(ui, pal, "Simulasi Galat Kartu Terlepas").clicked() {
                    if let Ok(mut rt) = global_runtime().lock() {
                        rt.simulate_desktop_scan(DesktopSimPreset::TagLostError);
                    }
                }
            });
        });
}

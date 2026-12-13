use std::fs;

use eframe::egui::{self, FontFamily, FontId, RichText, Rounding, Stroke, Ui};

use crate::core::hce::{KUNCINFC_CUSTOM_AID, NDEF_TYPE4_AID};
use crate::core::hex_util::bytes_to_hex_upper;
use crate::core::vault::{
    export_encrypted_backup, import_encrypted_backup, ThemePreference,
};
use crate::hardware::{global_runtime, NfcOperationMode};
use crate::ui::theme::{HardwarePalette, ViewportClass};
use crate::ui::widgets::{
    paint_focus_ring_if_focused, primary_copper_button, secondary_action_button,
    state_notice_panel, tech_tag,
};

#[derive(Debug, Default)]
pub struct DiagnosticsViewState {
    pub backup_passphrase: String,
    pub backup_payload_text: String,
    pub backup_feedback: Option<(bool, String)>,
}

pub fn render_diagnostics_tab(
    ui: &mut Ui,
    pal: &HardwarePalette,
    viewport: ViewportClass,
    state: &mut DiagnosticsViewState,
) {
    let (caps, mode_label, active_card_summary, apdu_logs, current_theme, storage_dir) = {
        let Ok(rt) = global_runtime().lock() else {
            return;
        };
        let mode_str = match &rt.mode {
            NfcOperationMode::IdleHce => "Siaga Emulasi HCE (Mendengarkan Pembaca Pintu)",
            NfcOperationMode::ScanningOriginal { .. } => "Mode Pembaca RF Aktif (Memindai Kartu)",
            NfcOperationMode::WritingBackup { .. } => "Mode Penulis RF Aktif (Menulis Kartu Kosong)",
        };
        let active_str = rt
            .vault
            .active_card()
            .map(|c| format!("{} ({})", c.name, c.family.label()))
            .unwrap_or_else(|| String::from("Belum ada kartu aktif"));
        (
            rt.capabilities.clone(),
            String::from(mode_str),
            active_str,
            rt.apdu_logs.clone(),
            rt.vault.theme,
            rt.storage_dir.clone(),
        )
    };

    if viewport == ViewportClass::CompactPhone {
        render_hardware_and_guide_column(ui, pal, &caps, &mode_label, &active_card_summary);
        ui.add_space(14.0);
        render_apdu_and_settings_column(
            ui,
            pal,
            state,
            &apdu_logs,
            current_theme,
            &storage_dir,
        );
    } else {
        ui.columns(2, |cols| {
            render_hardware_and_guide_column(
                &mut cols[0],
                pal,
                &caps,
                &mode_label,
                &active_card_summary,
            );
            render_apdu_and_settings_column(
                &mut cols[1],
                pal,
                state,
                &apdu_logs,
                current_theme,
                &storage_dir,
            );
        });
    }
}

fn render_hardware_and_guide_column(
    ui: &mut Ui,
    pal: &HardwarePalette,
    caps: &crate::hardware::HardwareCapabilities,
    mode_label: &str,
    active_card_summary: &str,
) {
    egui::Frame::none()
        .fill(pal.bg_surface)
        .stroke(Stroke::new(1.3_f32, pal.border_strong))
        .rounding(Rounding::same(8.0))
        .inner_margin(egui::Margin::same(16.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new("Status Perangkat Keras NFC & HCE")
                    .size(17.0)
                    .strong()
                    .color(pal.text_primary),
            );
            ui.add_space(8.0);

            let nfc_status = if caps.is_desktop_simulator {
                ("[SIMULASI] Lingkungan Uji Desktop", pal.status_warn)
            } else if !caps.nfc_supported {
                ("[TIDAK ADA] Modul NFC Tidak Ditemukan", pal.status_err)
            } else if !caps.nfc_enabled {
                ("[NONAKTIF] NFC Dimatikan di Pengaturan", pal.status_warn)
            } else {
                ("[SIAP] Adaptor NFC Aktif", pal.status_ok)
            };

            let hce_status = if caps.is_desktop_simulator {
                ("[SIMULASI] Mesin APDU Rust Aktif", pal.status_ok)
            } else if caps.hce_supported {
                ("[DIDUKUNG] Layanan HostApduService Terdaftar", pal.status_ok)
            } else {
                ("[TIDAK DIDUKUNG] Fitur HCE Tidak Tersedia", pal.status_err)
            };

            diag_row(ui, pal, "Adaptor NFC", nfc_status.0, nfc_status.1);
            diag_row(ui, pal, "Emulasi HCE", hce_status.0, hce_status.1);
            diag_row(ui, pal, "Status Antena", mode_label, pal.text_primary);
            diag_row(ui, pal, "Kartu HCE Aktif", active_card_summary, pal.text_primary);
            diag_row(
                ui,
                pal,
                "AID Standar Type 4",
                &bytes_to_hex_upper(&NDEF_TYPE4_AID),
                pal.text_secondary,
            );
            diag_row(
                ui,
                pal,
                "AID Kustom KunciNFC",
                &bytes_to_hex_upper(&KUNCINFC_CUSTOM_AID),
                pal.text_secondary,
            );
        });

    ui.add_space(14.0);

    // Honest hardware reality section (C-5 & R-36: real technical facts, zero exaggerated claims)
    egui::Frame::none()
        .fill(pal.bg_surface)
        .stroke(Stroke::new(1.3_f32, pal.border_strong))
        .rounding(Rounding::same(8.0))
        .inner_margin(egui::Margin::same(16.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new("Panduan Kompatibilitas Pintu Apartemen & Gerbang")
                    .size(16.5)
                    .strong()
                    .color(pal.text_primary),
            );
            ui.add_space(6.0);
            ui.label(
                RichText::new(
                    "1. Pembaca ISO-DEP / Smart Reader / NDEF (Layer 4): Ponsel Android dapat langsung menggantikan kartu fisik melalui fitur Aktifkan di HP (Host Card Emulation). Cukup buka kunci layar ponsel dan tempelkan punggung ponsel ke pembaca.",
                )
                .size(13.5)
                .color(pal.text_secondary),
            );
            ui.add_space(6.0);
            ui.label(
                RichText::new(
                    "2. Pembaca UID Statis MIFARE Classic 1K (Layer 3): Demi keamanan sistem operasi, firmware NFC Android tanpa akses root menghasilkan UID acak setiap kali ditempel. Untuk pembaca apartemen/perumahan lama yang hanya memeriksa UID 4-byte, simpan dump kartu Anda di KunciNFC lalu gunakan menu Tulis ke Kartu Cadangan untuk membuat kartu/stiker CUID fisik cadangan kapan saja.",
                )
                .size(13.5)
                .color(pal.text_secondary),
            );
        });
}

fn diag_row(
    ui: &mut Ui,
    pal: &HardwarePalette,
    key: &str,
    val: &str,
    val_color: egui::Color32,
) {
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(format!("{}:", key))
                .size(13.5)
                .strong()
                .color(pal.text_secondary),
        );
        ui.label(
            RichText::new(val)
                .font(FontId::new(13.0, FontFamily::Monospace))
                .color(val_color),
        );
    });
    ui.add_space(4.0);
}

fn render_apdu_and_settings_column(
    ui: &mut Ui,
    pal: &HardwarePalette,
    state: &mut DiagnosticsViewState,
    apdu_logs: &[crate::core::hce::ApduLogEntry],
    current_theme: ThemePreference,
    storage_dir: &std::path::Path,
) {
    // Theme toggle block (R-21 & R-34: both Light and Dark themes fully functional)
    egui::Frame::none()
        .fill(pal.bg_surface)
        .stroke(Stroke::new(1.3_f32, pal.border_strong))
        .rounding(Rounding::same(8.0))
        .inner_margin(egui::Margin::same(16.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new("Tema Tampilan Aplikasi")
                    .size(16.5)
                    .strong()
                    .color(pal.text_primary),
            );
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                if theme_choice_btn(
                    ui,
                    pal,
                    "Mode Terang (Kertas Hangat)",
                    current_theme == ThemePreference::Light,
                ) {
                    if let Ok(mut rt) = global_runtime().lock() {
                        rt.vault.theme = ThemePreference::Light;
                        let _ = rt.persist_vault();
                    }
                }
                if theme_choice_btn(
                    ui,
                    pal,
                    "Mode Gelap (Arang Lapangan)",
                    current_theme == ThemePreference::Dark,
                ) {
                    if let Ok(mut rt) = global_runtime().lock() {
                        rt.vault.theme = ThemePreference::Dark;
                        let _ = rt.persist_vault();
                    }
                }
            });
        });

    ui.add_space(14.0);

    // Real APDU Traffic Log with Empty State & Self-Verification Handshake Button (R-27)
    egui::Frame::none()
        .fill(pal.bg_surface)
        .stroke(Stroke::new(1.3_f32, pal.border_strong))
        .rounding(Rounding::same(8.0))
        .inner_margin(egui::Margin::same(16.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(format!("Log Komunikasi APDU HCE ({})", apdu_logs.len()))
                    .size(16.5)
                    .strong()
                    .color(pal.text_primary),
            );
            ui.add_space(6.0);

            if apdu_logs.is_empty() {
                if state_notice_panel(
                    ui,
                    pal,
                    "LOG APDU KOSONG",
                    "Belum ada permintaan APDU dari pembaca pintu",
                    "Saat ponsel ditempelkan ke pembaca pintu ISO-DEP, perintah SELECT AID dan READ BINARY akan tercatat di sini secara langsung.",
                    pal.border_strong,
                    Some("Uji Handshake APDU Lokal"),
                ) {
                    run_local_apdu_self_test();
                }
            } else {
                ui.horizontal_wrapped(|ui| {
                    if secondary_action_button(ui, pal, "Uji Handshake APDU Lokal").clicked() {
                        run_local_apdu_self_test();
                    }
                    if secondary_action_button(ui, pal, "Salin Log").clicked() {
                        let dump = apdu_logs
                            .iter()
                            .map(|l| {
                                format!(
                                    "[{}] {} | C: {} -> R: {} ({})",
                                    l.timestamp_unix_secs,
                                    l.card_name,
                                    l.command_hex,
                                    l.response_hex,
                                    l.summary
                                )
                            })
                            .collect::<Vec<_>>()
                            .join("\n");
                        ui.ctx().copy_text(dump);
                    }
                    if secondary_action_button(ui, pal, "Bersihkan Log").clicked() {
                        if let Ok(mut rt) = global_runtime().lock() {
                            rt.apdu_logs.clear();
                        }
                    }
                });

                ui.add_space(8.0);
                for entry in apdu_logs.iter().take(12) {
                    egui::Frame::none()
                        .fill(pal.bg_recessed)
                        .stroke(Stroke::new(1.0_f32, pal.border_strong))
                        .rounding(Rounding::same(4.0))
                        .inner_margin(egui::Margin::symmetric(10.0, 8.0))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(
                                RichText::new(format!(
                                    "Kartu: {} | {}",
                                    entry.card_name, entry.summary
                                ))
                                .size(12.5)
                                .strong()
                                .color(pal.text_primary),
                            );
                            ui.label(
                                RichText::new(format!("CMD : {}", entry.command_hex))
                                    .font(FontId::new(12.0, FontFamily::Monospace))
                                    .color(pal.text_secondary),
                            );
                            ui.label(
                                RichText::new(format!("RESP: {}", entry.response_hex))
                                    .font(FontId::new(12.0, FontFamily::Monospace))
                                    .color(pal.status_ok),
                            );
                        });
                    ui.add_space(4.0);
                }
            }
        });

    ui.add_space(14.0);

    // Encrypted Vault Backup & Restore (ChaCha20-Poly1305)
    egui::Frame::none()
        .fill(pal.bg_surface)
        .stroke(Stroke::new(1.3_f32, pal.border_strong))
        .rounding(Rounding::same(8.0))
        .inner_margin(egui::Margin::same(16.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            tech_tag(
                ui,
                pal,
                "ENKRIPSI CHACHA20-POLY1305",
                pal.accent_copper,
            );
            ui.add_space(6.0);
            ui.label(
                RichText::new("Cadangkan & Pulihkan Brankas Kartu")
                    .size(16.5)
                    .strong()
                    .color(pal.text_primary),
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new(format!(
                    "Lokasi brankas lokal: {}",
                    storage_dir.display()
                ))
                .size(12.5)
                .color(pal.text_secondary),
            );

            ui.add_space(8.0);
            ui.label("Kata Sandi Enkripsi Cadangan:");
            ui.add(
                egui::TextEdit::singleline(&mut state.backup_passphrase)
                    .password(true)
                    .hint_text("Minimal 6 karakter")
                    .desired_width(f32::INFINITY),
            );

            ui.add_space(6.0);
            ui.label("Isi Paket Cadangan Terenkripsi (JSON .knfc):");
            ui.add(
                egui::TextEdit::multiline(&mut state.backup_payload_text)
                    .hint_text("Tempel teks paket KUNCINFC_ENC_V1 di sini untuk memulihkan, atau tekan tombol Ekspor di bawah.")
                    .desired_rows(4)
                    .font(FontId::new(12.0, FontFamily::Monospace))
                    .desired_width(f32::INFINITY),
            );

            if let Some((ok, msg)) = &state.backup_feedback {
                ui.add_space(6.0);
                let col = if *ok { pal.status_ok } else { pal.status_err };
                ui.label(RichText::new(msg).color(col).strong());
            }

            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                if primary_copper_button(ui, pal, "Ekspor Cadangan Terenkripsi").clicked() {
                    if let Ok(rt) = global_runtime().lock() {
                        match export_encrypted_backup(&rt.vault, &state.backup_passphrase) {
                            Ok(enc_json) => {
                                let out_file = rt.storage_dir.join("kuncinfc_backup.knfc");
                                let _ = fs::create_dir_all(&rt.storage_dir);
                                let file_note = match fs::write(&out_file, enc_json.as_bytes()) {
                                    Ok(()) => format!(
                                        "Disimpan ke {} dan disalin ke papan klip.",
                                        out_file.display()
                                    ),
                                    Err(_) => String::from("Disalin ke papan klip."),
                                };
                                ui.ctx().copy_text(enc_json.clone());
                                state.backup_payload_text = enc_json;
                                state.backup_feedback = Some((
                                    true,
                                    format!("Ekspor cadangan berhasil. {}", file_note),
                                ));
                            }
                            Err(e) => {
                                state.backup_feedback = Some((false, e));
                            }
                        }
                    }
                }

                if secondary_action_button(ui, pal, "Pulihkan dari Cadangan").clicked() {
                    match import_encrypted_backup(
                        &state.backup_payload_text,
                        &state.backup_passphrase,
                    ) {
                        Ok(restored_vault) => {
                            let count = restored_vault.cards.len();
                            if let Ok(mut rt) = global_runtime().lock() {
                                rt.vault = restored_vault;
                                match rt.persist_vault() {
                                    Ok(()) => {
                                        state.backup_feedback = Some((
                                            true,
                                            format!(
                                                "Berhasil memulihkan {} kartu akses ke brankas ponsel.",
                                                count
                                            ),
                                        ));
                                    }
                                    Err(e) => {
                                        state.backup_feedback = Some((false, e));
                                    }
                                }
                            }
                        }
                        Err(e) => {
                            state.backup_feedback = Some((false, e));
                        }
                    }
                }
            });
        });
}

fn theme_choice_btn(ui: &mut Ui, pal: &HardwarePalette, label: &str, active: bool) -> bool {
    let fill = if active {
        pal.accent_copper
    } else {
        pal.bg_surface
    };
    let fg = if active {
        pal.text_on_accent
    } else {
        pal.text_primary
    };
    let btn = egui::Button::new(RichText::new(label).color(fg).strong().size(13.5))
        .fill(fill)
        .stroke(Stroke::new(
            1.3_f32,
            if active {
                pal.accent_copper
            } else {
                pal.border_strong
            },
        ))
        .rounding(Rounding::same(6.0))
        .min_size(egui::vec2(140.0, 48.0));
    let resp = ui.add(btn);
    paint_focus_ring_if_focused(ui, &resp, pal, 6);
    resp.clicked()
}

fn run_local_apdu_self_test() {
    if let Ok(mut rt) = global_runtime().lock() {
        // Standard NFC Forum Type 4 Tag ISO 7816-4 reader sequence
        let select_aid = [
            0x00, 0xA4, 0x04, 0x00, 0x07, 0xD2, 0x76, 0x00, 0x00, 0x85, 0x01, 0x01, 0x00,
        ];
        let select_ndef = [0x00, 0xA4, 0x00, 0x0C, 0x02, 0xE1, 0x04];
        let read_ndef = [0x00, 0xB0, 0x00, 0x00, 0x20];

        let _ = rt.handle_incoming_apdu(&select_aid);
        let _ = rt.handle_incoming_apdu(&select_ndef);
        let _ = rt.handle_incoming_apdu(&read_ndef);
        rt.handle_hce_deactivated(0);
    }
}

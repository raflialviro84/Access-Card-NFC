use eframe::egui::{self, FontFamily, FontId, RichText, Rounding, Stroke, Ui};

use crate::core::hce::CustomApduRule;
use crate::core::hex_util::{ascii_preview, bytes_to_spaced_hex, format_uid, parse_hex_clean};
use crate::core::ndef::NdefRecordData;
use crate::core::vault::{AccessCardProfile, CardCategory};
use crate::hardware::{global_runtime, NfcOperationMode};
use crate::ui::theme::{HardwarePalette, ViewportClass};
use crate::ui::widgets::{
    active_keycard_plaque, danger_outline_button, paint_focus_ring_if_focused,
    primary_copper_button, secondary_action_button, state_notice_panel, tech_tag,
};

#[derive(Debug, Default)]
pub struct WalletViewState {
    pub category_filter: Option<CardCategory>,
    pub selected_inspector_id: Option<String>,
    pub confirm_delete_id: Option<String>,
    pub edit_card_id: Option<String>,
    pub edit_name: String,
    pub edit_location: String,
    pub edit_category: CardCategoryOption,
    pub edit_custom_aid_hex: String,
    pub new_ndef_text: String,
    pub new_rule_label: String,
    pub new_rule_prefix_hex: String,
    pub new_rule_resp_hex: String,
    pub form_feedback: Option<(bool, String)>,
    pub simulated_loading: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CardCategoryOption {
    #[default]
    Apartemen,
    GerbangPerumahan,
    Kantor,
    Lainnya,
}

impl CardCategoryOption {
    pub fn from_cat(c: CardCategory) -> Self {
        match c {
            CardCategory::Apartemen => Self::Apartemen,
            CardCategory::GerbangPerumahan => Self::GerbangPerumahan,
            CardCategory::Kantor => Self::Kantor,
            CardCategory::Lainnya => Self::Lainnya,
        }
    }

    pub fn to_cat(self) -> CardCategory {
        match self {
            Self::Apartemen => CardCategory::Apartemen,
            Self::GerbangPerumahan => CardCategory::GerbangPerumahan,
            Self::Kantor => CardCategory::Kantor,
            Self::Lainnya => CardCategory::Lainnya,
        }
    }
}

pub enum WalletNavAction {
    None,
    GoToScanOriginal,
    GoToWriteCard(String),
    GoToBackupRestore,
}

pub fn render_wallet_tab(
    ui: &mut Ui,
    pal: &HardwarePalette,
    viewport: ViewportClass,
    state: &mut WalletViewState,
) -> WalletNavAction {
    let mut nav_action = WalletNavAction::None;

    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        if state.confirm_delete_id.is_some() {
            state.confirm_delete_id = None;
        } else if state.edit_card_id.is_some() {
            state.edit_card_id = None;
            state.form_feedback = None;
        } else if viewport == ViewportClass::CompactPhone && state.selected_inspector_id.is_some()
        {
            state.selected_inspector_id = None;
        }
    }

    let (cards, active_id, load_err, hce_listening) = {
        let Ok(rt) = global_runtime().lock() else {
            state_notice_panel(
                ui,
                pal,
                "GALAT KUNCI MEMORI",
                "Status brankas sedang tidak dapat diakses",
                "Muat ulang halaman aplikasi untuk memulihkan sesi kunci.",
                pal.status_err,
                None,
            );
            return WalletNavAction::None;
        };
        (
            rt.vault.cards.clone(),
            rt.vault.active_hce_card_id.clone(),
            rt.vault_load_error.clone(),
            matches!(rt.mode, NfcOperationMode::IdleHce),
        )
    };

    // Required UI State 1: Loading state (R-27)
    if state.simulated_loading {
        state_notice_panel(
            ui,
            pal,
            "MEMUAT DATA",
            "Membaca brankas kartu akses dari penyimpanan lokal...",
            "Harap tunggu sebentar selagi indeks kartu dan konfigurasi HCE dimuat.",
            pal.border_strong,
            None,
        );
        return WalletNavAction::None;
    }

    // Required UI State 2: Error state when vault file is corrupted or unreadable (R-27)
    if let Some(err_msg) = load_err {
        let reset_clicked = state_notice_panel(
            ui,
            pal,
            "GALAT PENYIMPANAN",
            "Berkas brankas kartu tidak dapat dibaca",
            &format!(
                "{} Anda dapat memulihkan dari paket cadangan terenkripsi atau membuat brankas kosong baru.",
                err_msg
            ),
            pal.status_err,
            Some("Buka Pemulihan Cadangan"),
        );
        if reset_clicked {
            return WalletNavAction::GoToBackupRestore;
        }
        ui.add_space(8.0);
        if secondary_action_button(ui, pal, "Buat Ulang Brankas Kosong").clicked() {
            if let Ok(mut rt) = global_runtime().lock() {
                rt.vault.cards.clear();
                rt.vault.active_hce_card_id = None;
                let _ = rt.persist_vault();
            }
        }
        return WalletNavAction::None;
    }

    // Required UI State 3: Empty state on first run (R-27)
    if cards.is_empty() {
        if state_notice_panel(
            ui,
            pal,
            "BRANKAS KOSONG",
            "Belum ada kartu akses yang tersimpan di ponsel ini",
            "Pindai kartu akses apartemen atau gerbang perumahan Anda untuk menyimpan salinan datanya ke ponsel, mengaktifkan emulasi HCE, atau menduplikatnya ke kartu fisik cadangan.",
            pal.accent_copper,
            Some("Pindai Kartu Akses Pertama"),
        ) {
            return WalletNavAction::GoToScanOriginal;
        }
        return WalletNavAction::None;
    }

    let is_split = viewport != ViewportClass::CompactPhone;

    if is_split {
        ui.columns(2, |cols| {
            let act = render_left_card_column(
                &mut cols[0],
                pal,
                state,
                &cards,
                active_id.as_deref(),
                hce_listening,
                true,
            );
            if !matches!(act, WalletNavAction::None) {
                nav_action = act;
            }

            let target_id = state
                .selected_inspector_id
                .clone()
                .or_else(|| active_id.clone())
                .or_else(|| cards.first().map(|c| c.id.clone()));

            if let Some(cid) = target_id {
                if let Some(card) = cards.iter().find(|c| c.id == cid) {
                    let act2 = render_card_inspector_panel(&mut cols[1], pal, state, card, false);
                    if !matches!(act2, WalletNavAction::None) {
                        nav_action = act2;
                    }
                }
            }
        });
    } else {
        // On compact phone, show full-width detail inspector when user taps "Rincian Dump", else list.
        if let Some(cid) = state.selected_inspector_id.clone() {
            if let Some(card) = cards.iter().find(|c| c.id == cid) {
                let act = render_card_inspector_panel(ui, pal, state, card, true);
                if !matches!(act, WalletNavAction::None) {
                    nav_action = act;
                }
            } else {
                state.selected_inspector_id = None;
            }
        } else {
            nav_action = render_left_card_column(
                ui,
                pal,
                state,
                &cards,
                active_id.as_deref(),
                hce_listening,
                false,
            );
        }
    }

    nav_action
}

fn render_left_card_column(
    ui: &mut Ui,
    pal: &HardwarePalette,
    state: &mut WalletViewState,
    cards: &[AccessCardProfile],
    active_id: Option<&str>,
    hce_listening: bool,
    is_split: bool,
) -> WalletNavAction {
    let mut nav_action = WalletNavAction::None;

    // Focal point of screen: the single active HCE keycard plaque at the top (DESIGN.md Part 3).
    if let Some(aid) = active_id {
        if let Some(active_card) = cards.iter().find(|c| c.id == aid) {
            ui.label(
                RichText::new("Kartu Emulasi Ponsel Aktif")
                    .size(13.0)
                    .strong()
                    .color(pal.text_secondary),
            );
            ui.add_space(4.0);
            active_keycard_plaque(ui, pal, active_card, hce_listening);
            ui.add_space(16.0);
        }
    }

    // Category filter bar
    ui.horizontal_wrapped(|ui| {
        let all_selected = state.category_filter.is_none();
        if filter_chip(ui, pal, "Semua", all_selected) {
            state.category_filter = None;
        }
        for cat in CardCategory::ALL {
            let selected = state.category_filter == Some(cat);
            if filter_chip(ui, pal, cat.label(), selected) {
                state.category_filter = Some(cat);
            }
        }
    });

    ui.add_space(10.0);

    let filtered: Vec<&AccessCardProfile> = cards
        .iter()
        .filter(|c| state.category_filter.is_none_or(|f| c.category == f))
        .collect();

    // Distinct filtered-empty state (antislop-ui: filtered to nothing differs from first run)
    if filtered.is_empty() {
        let cat_name = state
            .category_filter
            .map(|c| c.label())
            .unwrap_or("terpilih");
        if state_notice_panel(
            ui,
            pal,
            "FILTER KOSONG",
            &format!("Tidak ada kartu pada kategori {}", cat_name),
            "Kartu Anda tersimpan pada kategori lain. Reset filter untuk menampilkan seluruh kartu.",
            pal.border_strong,
            Some("Tampilkan Semua Kategori"),
        ) {
            state.category_filter = None;
        }
        return nav_action;
    }

    ui.label(
        RichText::new(format!("Daftar Kartu Tersimpan ({})", filtered.len()))
            .size(13.5)
            .strong()
            .color(pal.text_secondary),
    );
    ui.add_space(4.0);

    for card in filtered {
        let is_active = active_id == Some(card.id.as_str());
        let is_inspected = is_split && state.selected_inspector_id.as_deref() == Some(&card.id);
        let border_col = if is_active || is_inspected {
            pal.accent_copper
        } else {
            pal.border_strong
        };

        egui::Frame::none()
            .fill(pal.bg_surface)
            .stroke(Stroke::new(if is_active { 1.8_f32 } else { 1.2_f32 }, border_col))
            .rounding(Rounding::same(12.0))
            .inner_margin(egui::Margin::same(14.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(&card.name)
                            .size(16.0)
                            .strong()
                            .color(pal.text_primary),
                    );
                    tech_tag(ui, pal, card.category.label(), pal.border_strong);
                    if is_active {
                        tech_tag(ui, pal, "[HCE AKTIF]", pal.status_ok);
                    }
                });

                ui.add_space(4.0);
                ui.label(
                    RichText::new(format!(
                        "UID: {}  |  {}",
                        format_uid(&card.uid),
                        card.family.label()
                    ))
                    .font(FontId::new(12.5, FontFamily::Monospace))
                    .color(pal.text_secondary),
                );
                ui.label(
                    RichText::new(card.memory_summary())
                        .size(12.5)
                        .color(pal.text_secondary),
                );

                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    if !is_active {
                        if primary_copper_button(ui, pal, "Aktifkan di HP").clicked() {
                            if let Ok(mut rt) = global_runtime().lock() {
                                rt.vault.active_hce_card_id = Some(card.id.clone());
                                let _ = rt.persist_vault();
                            }
                        }
                    }
                    if secondary_action_button(ui, pal, "Rincian & Ubah").clicked() {
                        state.selected_inspector_id = Some(card.id.clone());
                    }
                    if secondary_action_button(ui, pal, "Duplikat ke Fisik").clicked() {
                        nav_action = WalletNavAction::GoToWriteCard(card.id.clone());
                    }
                });
            });
        ui.add_space(8.0);
    }

    ui.add_space(8.0);
    if secondary_action_button(ui, pal, "Tambah Kartu Akses Baru").clicked() {
        nav_action = WalletNavAction::GoToScanOriginal;
    }

    nav_action
}

fn filter_chip(ui: &mut Ui, pal: &HardwarePalette, label: &str, selected: bool) -> bool {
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
    let stroke_col = if selected {
        pal.accent_copper
    } else {
        pal.border_strong
    };

    let btn = egui::Button::new(RichText::new(label).color(fg).size(13.5).strong())
        .fill(fill)
        .stroke(Stroke::new(1.2_f32, stroke_col))
        .rounding(Rounding::same(6.0))
        .min_size(egui::vec2(48.0, 44.0));
    let resp = ui.add(btn);
    paint_focus_ring_if_focused(ui, &resp, pal, 6);
    resp.clicked()
}

fn render_card_inspector_panel(
    ui: &mut Ui,
    pal: &HardwarePalette,
    state: &mut WalletViewState,
    card: &AccessCardProfile,
    show_back_button: bool,
) -> WalletNavAction {
    let mut nav_action = WalletNavAction::None;

    if show_back_button {
        if secondary_action_button(ui, pal, "Kembali ke Daftar Kartu").clicked() {
            state.selected_inspector_id = None;
            state.edit_card_id = None;
            state.confirm_delete_id = None;
            return WalletNavAction::None;
        }
        ui.add_space(8.0);
    }

    egui::Frame::none()
        .fill(pal.bg_surface)
        .stroke(Stroke::new(1.5_f32, pal.border_strong))
        .rounding(Rounding::same(8.0))
        .inner_margin(egui::Margin::same(16.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());

            ui.label(
                RichText::new(format!("Inspeksi Memori: {}", card.name))
                    .size(18.0)
                    .strong()
                    .color(pal.text_primary),
            );
            ui.label(
                RichText::new(format!("UID: {}", format_uid(&card.uid)))
                    .font(FontId::new(13.5, FontFamily::Monospace))
                    .color(pal.text_secondary),
            );
            ui.add_space(6.0);

            let cap = card.emulation_capability();
            ui.label(
                RichText::new(cap.explanation())
                    .size(13.5)
                    .color(pal.text_secondary),
            );

            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                if secondary_action_button(ui, pal, "Salin UID Hex").clicked() {
                    ui.ctx()
                        .copy_text(crate::core::hex_util::bytes_to_hex_upper(&card.uid));
                    state.form_feedback = Some((
                        true,
                        String::from("UID kartu telah disalin ke papan klip."),
                    ));
                }
                if secondary_action_button(ui, pal, "Ubah Profil & HCE").clicked() {
                    state.edit_card_id = Some(card.id.clone());
                    state.edit_name = card.name.clone();
                    state.edit_location = card.location_note.clone();
                    state.edit_category = CardCategoryOption::from_cat(card.category);
                    state.edit_custom_aid_hex = card
                        .custom_hce_aid
                        .as_ref()
                        .map(|a| crate::core::hex_util::bytes_to_hex_upper(a))
                        .unwrap_or_default();
                    state.form_feedback = None;
                }
                if secondary_action_button(ui, pal, "Tulis ke Kartu Kosong").clicked() {
                    nav_action = WalletNavAction::GoToWriteCard(card.id.clone());
                }
                if danger_outline_button(ui, pal, "Hapus Kartu").clicked() {
                    state.confirm_delete_id = Some(card.id.clone());
                }
            });

            if let Some((ok, msg)) = &state.form_feedback {
                ui.add_space(6.0);
                let col = if *ok { pal.status_ok } else { pal.status_err };
                ui.label(RichText::new(msg).color(col).strong());
            }

            // Delete confirmation dialog block (closable with Escape or Batal)
            if state.confirm_delete_id.as_deref() == Some(&card.id) {
                ui.add_space(10.0);
                egui::Frame::none()
                    .fill(pal.bg_recessed)
                    .stroke(Stroke::new(1.5_f32, pal.status_err))
                    .rounding(Rounding::same(6.0))
                    .inner_margin(egui::Margin::same(12.0))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(format!(
                                "Hapus permanen '{}' dari brankas ponsel?",
                                card.name
                            ))
                            .strong()
                            .color(pal.text_primary),
                        );
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            if danger_outline_button(ui, pal, "Ya, Hapus Sekarang").clicked() {
                                if let Ok(mut rt) = global_runtime().lock() {
                                    rt.vault.delete_card(&card.id);
                                    let _ = rt.persist_vault();
                                }
                                state.confirm_delete_id = None;
                                state.selected_inspector_id = None;
                            }
                            if secondary_action_button(ui, pal, "Batal").clicked() {
                                state.confirm_delete_id = None;
                            }
                        });
                    });
            }

            // Inline edit form for card metadata, NDEF payload, and custom HCE AID/APDU rules
            if state.edit_card_id.as_deref() == Some(&card.id) {
                ui.add_space(12.0);
                render_card_edit_form(ui, pal, state, card);
            }

            ui.add_space(12.0);
            ui.separator();
            ui.add_space(8.0);

            // NDEF Records section
            ui.label(
                RichText::new(format!("Rekaman NDEF ({})", card.ndef_records.len()))
                    .size(14.5)
                    .strong()
                    .color(pal.text_primary),
            );
            if card.ndef_records.is_empty() {
                ui.label(
                    RichText::new("Kartu ini tidak menyimpan rekaman NDEF bawaan. Saat diemulasikan melalui HCE Type 4, KunciNFC mengirimkan token UID kartu secara otomatis.")
                        .size(13.0)
                        .color(pal.text_secondary),
                );
            } else {
                for (idx, rec) in card.ndef_records.iter().enumerate() {
                    ui.label(
                        RichText::new(format!("#{}: {}", idx + 1, rec.human_summary()))
                            .font(FontId::new(13.0, FontFamily::Monospace))
                            .color(pal.text_primary),
                    );
                }
            }

            // Custom APDU Rules section
            if !card.custom_apdu_rules.is_empty() {
                ui.add_space(10.0);
                ui.label(
                    RichText::new("Aturan Respons APDU HCE Kustom")
                        .size(14.5)
                        .strong()
                        .color(pal.text_primary),
                );
                for rule in &card.custom_apdu_rules {
                    ui.label(
                        RichText::new(format!(
                            "{}: {} -> {} 90 00",
                            rule.label,
                            bytes_to_spaced_hex(&rule.match_prefix, " "),
                            bytes_to_spaced_hex(&rule.response_payload, " ")
                        ))
                        .font(FontId::new(12.5, FontFamily::Monospace))
                        .color(pal.text_secondary),
                    );
                }
            }

            // MIFARE Classic Sector Hex Dump
            if let Some(mc) = &card.mifare_classic {
                ui.add_space(12.0);
                ui.label(
                    RichText::new(format!(
                        "Dump Memori MIFARE Classic ({} byte, {}/{} sektor terbuka)",
                        mc.size_bytes,
                        mc.readable_sector_count(),
                        mc.sectors.len()
                    ))
                    .size(14.5)
                    .strong()
                    .color(pal.text_primary),
                );
                ui.add_space(4.0);

                for sec in &mc.sectors {
                    let header_txt = if sec.authenticated {
                        format!("Sektor {:02} [Terbaca]", sec.sector_index)
                    } else {
                        format!("Sektor {:02} [Terkunci Kunci Kustom]", sec.sector_index)
                    };
                    egui::CollapsingHeader::new(
                        RichText::new(header_txt)
                            .font(FontId::new(13.0, FontFamily::Monospace))
                            .color(if sec.authenticated {
                                pal.text_primary
                            } else {
                                pal.status_warn
                            }),
                    )
                    .default_open(sec.sector_index == 0)
                    .show(ui, |ui| {
                        if sec.blocks.is_empty() {
                            ui.label(
                                RichText::new("Kunci sektor tidak cocok dengan kamus kunci standar.")
                                    .size(12.5)
                                    .color(pal.text_secondary),
                            );
                        } else {
                            for (b_idx, blk) in sec.blocks.iter().enumerate() {
                                ui.label(
                                    RichText::new(format!(
                                        "B{:02}: {}  |{}|",
                                        b_idx,
                                        bytes_to_spaced_hex(blk, " "),
                                        ascii_preview(blk)
                                    ))
                                    .font(FontId::new(12.0, FontFamily::Monospace))
                                    .color(pal.text_primary),
                                );
                            }
                        }
                    });
                }
            }

            // Ultralight / NTAG Page Dump
            if let Some(ul) = &card.ultralight {
                ui.add_space(12.0);
                ui.label(
                    RichText::new(format!(
                        "Dump Halaman {} ({} halaman x 4 byte)",
                        ul.tag_variant,
                        ul.pages.len()
                    ))
                    .size(14.5)
                    .strong()
                    .color(pal.text_primary),
                );
                for (p_idx, page) in ul.pages.iter().enumerate() {
                    ui.label(
                        RichText::new(format!(
                            "P{:03}: {}  |{}|",
                            p_idx,
                            bytes_to_spaced_hex(page, " "),
                            ascii_preview(page)
                        ))
                        .font(FontId::new(12.0, FontFamily::Monospace))
                        .color(pal.text_primary),
                    );
                }
            }
        });

    nav_action
}

fn render_card_edit_form(
    ui: &mut Ui,
    pal: &HardwarePalette,
    state: &mut WalletViewState,
    card: &AccessCardProfile,
) {
    egui::Frame::none()
        .fill(pal.bg_recessed)
        .stroke(Stroke::new(1.2_f32, pal.accent_copper))
        .rounding(Rounding::same(6.0))
        .inner_margin(egui::Margin::same(12.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new("Ubah Identitas & Parameter HCE Kartu")
                    .size(15.0)
                    .strong()
                    .color(pal.text_primary),
            );
            ui.add_space(6.0);

            ui.label("Nama Kartu:");
            ui.add(
                egui::TextEdit::singleline(&mut state.edit_name)
                    .hint_text("Contoh: Lift Apartemen Tower B")
                    .desired_width(f32::INFINITY),
            );

            ui.add_space(4.0);
            ui.label("Catatan Lokasi / Pintu:");
            ui.add(
                egui::TextEdit::singleline(&mut state.edit_location)
                    .hint_text("Contoh: Pintu Lobi Utama")
                    .desired_width(f32::INFINITY),
            );

            ui.add_space(4.0);
            ui.label("Kategori:");
            ui.horizontal_wrapped(|ui| {
                for (opt, lbl) in [
                    (CardCategoryOption::Apartemen, "Apartemen"),
                    (CardCategoryOption::GerbangPerumahan, "Gerbang Perumahan"),
                    (CardCategoryOption::Kantor, "Kantor"),
                    (CardCategoryOption::Lainnya, "Lainnya"),
                ] {
                    if filter_chip(ui, pal, lbl, state.edit_category == opt) {
                        state.edit_category = opt;
                    }
                }
            });

            ui.add_space(4.0);
            ui.label("AID Kustom HCE Opsional (5 sampai 16 byte hex):");
            ui.add(
                egui::TextEdit::singleline(&mut state.edit_custom_aid_hex)
                    .hint_text("Contoh: F04B554E434901")
                    .font(FontId::new(13.5, FontFamily::Monospace))
                    .desired_width(f32::INFINITY),
            );

            ui.add_space(6.0);
            ui.label("Tambah Rekaman Teks NDEF untuk Emulasi HCE:");
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut state.new_ndef_text)
                        .hint_text("Contoh: TOKEN-UNIT-1204")
                        .desired_width(200.0),
                );
                if secondary_action_button(ui, pal, "Tambah NDEF").clicked() {
                    let trimmed = state.new_ndef_text.trim().to_string();
                    if trimmed.is_empty() {
                        state.form_feedback = Some((
                            false,
                            String::from("Isi teks rekaman NDEF sebelum menambahkan."),
                        ));
                    } else if let Ok(mut rt) = global_runtime().lock() {
                        if let Some(target) = rt.vault.cards.iter_mut().find(|c| c.id == card.id) {
                            target
                                .ndef_records
                                .push(NdefRecordData::new_text("id", &trimmed));
                            let _ = rt.persist_vault();
                            state.new_ndef_text.clear();
                            state.form_feedback = Some((
                                true,
                                String::from("Rekaman NDEF berhasil ditambahkan ke kartu."),
                            ));
                        }
                    }
                }
            });

            ui.add_space(6.0);
            ui.label("Tambah Aturan Respons APDU Kustom:");
            ui.add(
                egui::TextEdit::singleline(&mut state.new_rule_label)
                    .hint_text("Nama aturan, contoh: Baca Token Pintu")
                    .desired_width(f32::INFINITY),
            );
            ui.add(
                egui::TextEdit::singleline(&mut state.new_rule_prefix_hex)
                    .hint_text("Prefiks perintah hex, contoh: 80100000")
                    .font(FontId::new(13.0, FontFamily::Monospace))
                    .desired_width(f32::INFINITY),
            );
            ui.add(
                egui::TextEdit::singleline(&mut state.new_rule_resp_hex)
                    .hint_text("Payload respons hex, contoh: 04A29C11")
                    .font(FontId::new(13.0, FontFamily::Monospace))
                    .desired_width(f32::INFINITY),
            );
            if secondary_action_button(ui, pal, "Simpan Aturan APDU").clicked() {
                match (
                    parse_hex_clean(&state.new_rule_prefix_hex),
                    parse_hex_clean(&state.new_rule_resp_hex),
                ) {
                    (Ok(pref), Ok(resp)) if !pref.is_empty() => {
                        let lbl = if state.new_rule_label.trim().is_empty() {
                            String::from("Aturan Kustom")
                        } else {
                            state.new_rule_label.trim().to_string()
                        };
                        if let Ok(mut rt) = global_runtime().lock() {
                            if let Some(target) =
                                rt.vault.cards.iter_mut().find(|c| c.id == card.id)
                            {
                                target.custom_apdu_rules.push(CustomApduRule {
                                    label: lbl,
                                    match_prefix: pref,
                                    response_payload: resp,
                                });
                                let _ = rt.persist_vault();
                                state.new_rule_label.clear();
                                state.new_rule_prefix_hex.clear();
                                state.new_rule_resp_hex.clear();
                                state.form_feedback =
                                    Some((true, String::from("Aturan APDU berhasil ditambahkan.")));
                            }
                        }
                    }
                    _ => {
                        state.form_feedback = Some((
                            false,
                            String::from(
                                "Prefiks perintah dan payload respons harus berupa heksadesimal genap yang valid.",
                            ),
                        ));
                    }
                }
            }

            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                if primary_copper_button(ui, pal, "Simpan Perubahan").clicked() {
                    let clean_name = state.edit_name.trim().to_string();
                    if clean_name.is_empty() {
                        state.form_feedback =
                            Some((false, String::from("Nama kartu tidak boleh kosong.")));
                    } else {
                        let aid_parsed = if state.edit_custom_aid_hex.trim().is_empty() {
                            Ok(None)
                        } else {
                            parse_hex_clean(&state.edit_custom_aid_hex).and_then(|b| {
                                if (5..=16).contains(&b.len()) {
                                    Ok(Some(b))
                                } else {
                                    Err(String::from("Panjang AID kustom harus antara 5 sampai 16 byte."))
                                }
                            })
                        };

                        match aid_parsed {
                            Ok(custom_aid) => {
                                if let Ok(mut rt) = global_runtime().lock() {
                                    if let Some(target) =
                                        rt.vault.cards.iter_mut().find(|c| c.id == card.id)
                                    {
                                        target.name = clean_name;
                                        target.location_note =
                                            state.edit_location.trim().to_string();
                                        target.category = state.edit_category.to_cat();
                                        target.custom_hce_aid = custom_aid;
                                    }
                                    let _ = rt.persist_vault();
                                }
                                state.edit_card_id = None;
                                state.form_feedback = Some((
                                    true,
                                    String::from("Profil kartu berhasil diperbarui."),
                                ));
                            }
                            Err(e) => {
                                state.form_feedback = Some((false, e));
                            }
                        }
                    }
                }
                if secondary_action_button(ui, pal, "Tutup Formulir").clicked() {
                    state.edit_card_id = None;
                }
            });
        });
}

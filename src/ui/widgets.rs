use eframe::egui::{
    self, Align2, Color32, FontFamily, FontId, Pos2, Rect, Response, RichText, Rounding, Sense,
    Shadow, Stroke, Ui, Vec2,
};

use crate::core::chip::EmulationCapability;
use crate::core::hex_util::{bytes_to_hex_upper, format_uid};
use crate::core::vault::AccessCardProfile;
use crate::ui::theme::HardwarePalette;

// Draws the visible keyboard focus indicator (2.5dp copper border, >= 3:1 contrast) required by R-32.
pub fn paint_focus_ring_if_focused(ui: &Ui, response: &Response, pal: &HardwarePalette, radius: u8) {
    if response.has_focus() {
        let focus_rect = response.rect.expand(2.0);
        ui.painter().rect_stroke(
            focus_rect,
            Rounding::same(radius.saturating_add(2) as f32),
            Stroke::new(2.5_f32, pal.accent_copper),
        );
    }
}

// Geometric KunciNFC emblem: rounded ID-1 card silhouette + 3 concentric NFC induction waves.
pub fn draw_kuncinfc_mark(ui: &mut Ui, pal: &HardwarePalette, size: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let painter = ui.painter_at(rect);

    let card_rect = Rect::from_min_max(
        Pos2::new(rect.left() + size * 0.08, rect.top() + size * 0.20),
        Pos2::new(rect.left() + size * 0.64, rect.bottom() - size * 0.20),
    );
    painter.rect_filled(card_rect, Rounding::same(4.0), pal.bg_surface);
    painter.rect_stroke(
        card_rect,
        Rounding::same(4.0),
        Stroke::new(1.8_f32, pal.accent_copper),
    );

    let chip_rect = Rect::from_min_size(
        Pos2::new(card_rect.left() + size * 0.08, card_rect.center().y - size * 0.07),
        Vec2::new(size * 0.14, size * 0.14),
    );
    painter.rect_filled(chip_rect, Rounding::same(2.0), pal.accent_copper);

    // Concentric NFC RF wave arcs on the right side of the card.
    let center = Pos2::new(rect.left() + size * 0.62, rect.center().y);
    for step in 1..=3 {
        let r = size * (0.10 * step as f32);
        let mut pts = Vec::with_capacity(11);
        for i in -5..=5 {
            let angle = (i as f32 / 5.0) * 0.68;
            pts.push(Pos2::new(
                center.x + r * angle.cos(),
                center.y + r * angle.sin(),
            ));
        }
        painter.add(egui::Shape::line(pts, Stroke::new(1.8_f32, pal.accent_copper)));
    }

    resp
}

pub fn primary_copper_button(ui: &mut Ui, pal: &HardwarePalette, label: &str) -> Response {
    let btn = egui::Button::new(
        RichText::new(label)
            .color(pal.text_on_accent)
            .strong()
            .size(14.5),
    )
    .fill(pal.accent_copper)
    .stroke(Stroke::new(1.5_f32, pal.accent_copper))
    .rounding(Rounding::same(6.0))
    .min_size(Vec2::new(48.0, 48.0));

    let resp = ui.add(btn);
    paint_focus_ring_if_focused(ui, &resp, pal, 6);
    resp
}

pub fn secondary_action_button(ui: &mut Ui, pal: &HardwarePalette, label: &str) -> Response {
    let btn = egui::Button::new(RichText::new(label).color(pal.text_primary).size(14.0))
        .fill(pal.bg_surface)
        .stroke(Stroke::new(1.3_f32, pal.border_strong))
        .rounding(Rounding::same(6.0))
        .min_size(Vec2::new(48.0, 48.0));

    let resp = ui.add(btn);
    paint_focus_ring_if_focused(ui, &resp, pal, 6);
    resp
}

pub fn danger_outline_button(ui: &mut Ui, pal: &HardwarePalette, label: &str) -> Response {
    let btn = egui::Button::new(RichText::new(label).color(pal.status_err).strong().size(14.0))
        .fill(pal.bg_surface)
        .stroke(Stroke::new(1.5_f32, pal.status_err))
        .rounding(Rounding::same(6.0))
        .min_size(Vec2::new(48.0, 48.0));

    let resp = ui.add(btn);
    paint_focus_ring_if_focused(ui, &resp, pal, 6);
    resp
}

// Technical protocol chip (4dp radius per DESIGN.md R-11) pairing prefix symbol + text (never color-only).
pub fn tech_tag(ui: &mut Ui, pal: &HardwarePalette, text: &str, tone: Color32) {
    egui::Frame::none()
        .fill(pal.bg_recessed)
        .stroke(Stroke::new(1.0_f32, tone))
        .rounding(Rounding::same(4.0))
        .inner_margin(egui::Margin::symmetric(8.0, 4.0))
        .show(ui, |ui| {
            ui.label(RichText::new(text).color(tone).small().strong());
        });
}

// Renders the elevated physical ID-1 keycard plaque (12dp radius + copper antenna corner motif).
// Only real NFC cards use this physical plaque container (DESIGN.md R-14 & R-12).
pub fn active_keycard_plaque(
    ui: &mut Ui,
    pal: &HardwarePalette,
    card: &AccessCardProfile,
    hce_listening: bool,
) {
    let shadow = Shadow {
        offset: egui::vec2(0.0, 3.0),
        blur: 8.0,
        spread: 0.0,
        color: Color32::from_black_alpha(if pal.is_dark { 90 } else { 32 }),
    };

    let frame = egui::Frame::none()
        .fill(pal.bg_surface)
        .stroke(Stroke::new(2.0_f32, pal.accent_copper))
        .rounding(Rounding::same(12.0))
        .shadow(shadow)
        .inner_margin(egui::Margin::same(16.0));

    let resp = frame.show(ui, |ui| {
        ui.set_width(ui.available_width());

        ui.horizontal_wrapped(|ui| {
            let status_label = if hce_listening {
                "[AKTIF] Siap Ditempel ke Pembaca (HCE)"
            } else {
                "[JEDA] HCE Dijeda Selama Mode Pindai/Tulis"
            };
            let status_color = if hce_listening {
                pal.status_ok
            } else {
                pal.status_warn
            };
            tech_tag(ui, pal, status_label, status_color);
            tech_tag(ui, pal, card.category.label(), pal.border_strong);
        });

        ui.add_space(6.0);
        ui.label(
            RichText::new(&card.name)
                .size(21.0)
                .strong()
                .color(pal.text_primary),
        );
        if !card.location_note.trim().is_empty() {
            ui.label(
                RichText::new(&card.location_note)
                    .size(13.5)
                    .color(pal.text_secondary),
            );
        }

        ui.add_space(10.0);
        egui::Frame::none()
            .fill(pal.bg_recessed)
            .stroke(Stroke::new(1.0_f32, pal.border_strong))
            .rounding(Rounding::same(6.0))
            .inner_margin(egui::Margin::symmetric(12.0, 10.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new("UID KARTU")
                        .size(11.5)
                        .color(pal.text_secondary)
                        .strong(),
                );
                ui.label(
                    RichText::new(format_uid(&card.uid))
                        .font(FontId::new(17.0, FontFamily::Monospace))
                        .color(pal.text_primary)
                        .strong(),
                );

                let atqa_text = card
                    .atqa
                    .map(|a| bytes_to_hex_upper(&a))
                    .unwrap_or_else(|| String::from("-"));
                let sak_text = card
                    .sak
                    .map(|s| format!("0x{:02X}", s))
                    .unwrap_or_else(|| String::from("-"));
                ui.add_space(4.0);
                ui.label(
                    RichText::new(format!(
                        "IC: {}   |   ATQA: {}   |   SAK: {}",
                        card.family.label(),
                        atqa_text,
                        sak_text
                    ))
                    .font(FontId::new(12.5, FontFamily::Monospace))
                    .color(pal.text_secondary),
                );
            });

        ui.add_space(8.0);
        let cap = card.emulation_capability();
        let cap_tone = match &cap {
            EmulationCapability::DirectPhoneHce { .. } => pal.status_ok,
            EmulationCapability::PartialIsoDepHce { .. } => pal.status_warn,
            EmulationCapability::RequiresPhysicalBackupOrAidEnrollment { .. } => pal.status_warn,
        };
        ui.horizontal_wrapped(|ui| {
            tech_tag(ui, pal, cap.badge_text(), cap_tone);
            ui.label(
                RichText::new(card.memory_summary())
                    .size(12.5)
                    .color(pal.text_secondary),
            );
        });
    });

    // Identity motif: subtle copper coil corner bracket in the top-right of the active ID-1 card plaque.
    let r = resp.response.rect;
    let p = ui.painter();
    let corner = Pos2::new(r.right() - 14.0, r.top() + 14.0);
    p.line_segment(
        [Pos2::new(corner.x - 14.0, corner.y), corner],
        Stroke::new(2.0_f32, pal.accent_copper),
    );
    p.line_segment(
        [corner, Pos2::new(corner.x, corner.y + 14.0)],
        Stroke::new(2.0_f32, pal.accent_copper),
    );
    let _ = Align2::RIGHT_TOP;
}

pub fn state_notice_panel(
    ui: &mut Ui,
    pal: &HardwarePalette,
    tag_prefix: &str,
    title: &str,
    body: &str,
    border_color: Color32,
    cta_label: Option<&str>,
) -> bool {
    let mut clicked = false;
    egui::Frame::none()
        .fill(pal.bg_surface)
        .stroke(Stroke::new(1.5_f32, border_color))
        .rounding(Rounding::same(8.0))
        .inner_margin(egui::Margin::same(16.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            tech_tag(ui, pal, tag_prefix, border_color);
            ui.add_space(6.0);
            ui.label(
                RichText::new(title)
                    .size(16.5)
                    .strong()
                    .color(pal.text_primary),
            );
            ui.add_space(4.0);
            ui.label(RichText::new(body).size(14.0).color(pal.text_secondary));
            if let Some(btn_txt) = cta_label {
                ui.add_space(10.0);
                if primary_copper_button(ui, pal, btn_txt).clicked() {
                    clicked = true;
                }
            }
        });
    clicked
}

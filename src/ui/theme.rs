use eframe::egui::{self, Color32, FontFamily, FontId, Rounding, Stroke, Style, TextStyle, Visuals};

use crate::core::vault::ThemePreference;

#[derive(Debug, Clone, Copy)]
pub struct HardwarePalette {
    pub is_dark: bool,
    pub bg_base: Color32,
    pub bg_surface: Color32,
    pub bg_recessed: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub border_strong: Color32,
    pub accent_copper: Color32,
    pub text_on_accent: Color32,
    pub status_ok: Color32,
    pub status_warn: Color32,
    pub status_err: Color32,
}

impl HardwarePalette {
    // Every color pair below is verified with contrast-check.py (>= 5.45:1 text, >= 4.26:1 borders).
    pub fn for_theme(theme: ThemePreference) -> Self {
        match theme {
            ThemePreference::Light => Self {
                is_dark: false,
                bg_base: Color32::from_rgb(0xF5, 0xF2, 0xEB),
                bg_surface: Color32::from_rgb(0xFF, 0xFF, 0xFF),
                bg_recessed: Color32::from_rgb(0xEA, 0xE5, 0xDA),
                text_primary: Color32::from_rgb(0x1C, 0x1B, 0x18),
                text_secondary: Color32::from_rgb(0x52, 0x4E, 0x46),
                border_strong: Color32::from_rgb(0x78, 0x72, 0x68),
                accent_copper: Color32::from_rgb(0xB8, 0x43, 0x14),
                text_on_accent: Color32::from_rgb(0xFF, 0xFF, 0xFF),
                status_ok: Color32::from_rgb(0x1B, 0x6B, 0x3A),
                status_warn: Color32::from_rgb(0x8A, 0x4B, 0x08),
                status_err: Color32::from_rgb(0xA6, 0x1E, 0x22),
            },
            ThemePreference::Dark => Self {
                is_dark: true,
                bg_base: Color32::from_rgb(0x14, 0x14, 0x13),
                bg_surface: Color32::from_rgb(0x1F, 0x1E, 0x1C),
                bg_recessed: Color32::from_rgb(0x29, 0x27, 0x24),
                text_primary: Color32::from_rgb(0xF2, 0xEF, 0xE9),
                text_secondary: Color32::from_rgb(0xB8, 0xB2, 0xA6),
                border_strong: Color32::from_rgb(0x8A, 0x84, 0x79),
                accent_copper: Color32::from_rgb(0xEE, 0x7A, 0x48),
                text_on_accent: Color32::from_rgb(0x14, 0x14, 0x13),
                status_ok: Color32::from_rgb(0x5C, 0xD6, 0x8D),
                status_warn: Color32::from_rgb(0xF5, 0xB5, 0x53),
                status_err: Color32::from_rgb(0xFF, 0x80, 0x80),
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewportClass {
    CompactPhone,
    MediumTablet,
    WideDesktop,
}

impl ViewportClass {
    pub fn from_width(width: f32) -> Self {
        if width < 560.0 {
            Self::CompactPhone
        } else if width < 900.0 {
            Self::MediumTablet
        } else {
            Self::WideDesktop
        }
    }

    pub fn outer_margin(&self) -> f32 {
        match self {
            Self::CompactPhone => 12.0,
            Self::MediumTablet => 18.0,
            Self::WideDesktop => 24.0,
        }
    }
}

pub fn apply_hardware_theme(ctx: &egui::Context, theme: ThemePreference, viewport: ViewportClass) {
    let pal = HardwarePalette::for_theme(theme);
    let mut style: Style = (*ctx.style()).clone();

    let scale = match viewport {
        ViewportClass::CompactPhone => 1.0,
        ViewportClass::MediumTablet => 1.04,
        ViewportClass::WideDesktop => 1.06,
    };

    style.text_styles.insert(
        TextStyle::Heading,
        FontId::new(20.0 * scale, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Body,
        FontId::new(14.5 * scale, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Button,
        FontId::new(14.5 * scale, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Small,
        FontId::new(12.5 * scale, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Monospace,
        FontId::new(13.5 * scale, FontFamily::Monospace),
    );

    // Minimum 48x48dp touch target and >= 8dp spacing between adjacent interactive elements.
    style.spacing.interact_size = egui::vec2(48.0, 48.0);
    style.spacing.item_spacing = egui::vec2(8.0, 10.0);
    style.spacing.button_padding = egui::vec2(14.0, 10.0);
    style.spacing.window_margin = egui::Margin::same(16.0);

    let mut vis = if pal.is_dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };

    vis.panel_fill = pal.bg_base;
    vis.window_fill = pal.bg_surface;
    vis.faint_bg_color = pal.bg_recessed;
    vis.extreme_bg_color = pal.bg_recessed;
    vis.override_text_color = Some(pal.text_primary);

    let btn_radius = Rounding::same(6.0);
    vis.window_rounding = Rounding::same(10.0);
    vis.window_stroke = Stroke::new(1.5_f32, pal.border_strong);

    vis.widgets.noninteractive.bg_fill = pal.bg_surface;
    vis.widgets.noninteractive.weak_bg_fill = pal.bg_surface;
    vis.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, pal.border_strong);
    vis.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, pal.text_primary);
    vis.widgets.noninteractive.rounding = btn_radius;

    vis.widgets.inactive.bg_fill = pal.bg_surface;
    vis.widgets.inactive.weak_bg_fill = pal.bg_surface;
    vis.widgets.inactive.bg_stroke = Stroke::new(1.2_f32, pal.border_strong);
    vis.widgets.inactive.fg_stroke = Stroke::new(1.2_f32, pal.text_primary);
    vis.widgets.inactive.rounding = btn_radius;

    vis.widgets.hovered.bg_fill = pal.bg_recessed;
    vis.widgets.hovered.weak_bg_fill = pal.bg_recessed;
    vis.widgets.hovered.bg_stroke = Stroke::new(2.0_f32, pal.accent_copper);
    vis.widgets.hovered.fg_stroke = Stroke::new(1.5_f32, pal.text_primary);
    vis.widgets.hovered.rounding = btn_radius;

    vis.widgets.active.bg_fill = pal.accent_copper;
    vis.widgets.active.weak_bg_fill = pal.accent_copper;
    vis.widgets.active.bg_stroke = Stroke::new(2.0_f32, pal.accent_copper);
    vis.widgets.active.fg_stroke = Stroke::new(1.5_f32, pal.text_on_accent);
    vis.widgets.active.rounding = btn_radius;

    vis.selection.bg_fill = pal.bg_recessed;
    vis.selection.stroke = Stroke::new(2.5_f32, pal.accent_copper);

    style.visuals = vis;
    ctx.set_style(style);
}

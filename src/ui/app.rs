use eframe::egui::{self, RichText, Rounding, Stroke};

use crate::core::vault::ThemePreference;
use crate::hardware::{global_runtime, NfcOperationMode};
use crate::ui::tab_diagnostics::{render_diagnostics_tab, DiagnosticsViewState};
use crate::ui::tab_wallet::{render_wallet_tab, WalletNavAction, WalletViewState};
use crate::ui::tab_workbench::{
    render_workbench_tab, WorkbenchSubMode, WorkbenchViewState,
};
use crate::ui::theme::{apply_hardware_theme, HardwarePalette, ViewportClass};
use crate::ui::widgets::{draw_kuncinfc_mark, paint_focus_ring_if_focused};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MainTab {
    DompetKartu,
    PindaiDanTulis,
    DiagnostikPengaturan,
}

impl MainTab {
    pub fn title(&self) -> &'static str {
        match self {
            Self::DompetKartu => "Dompet Kartu",
            Self::PindaiDanTulis => "Pindai & Tulis",
            Self::DiagnostikPengaturan => "Diagnostik & Pengaturan",
        }
    }
}

pub struct KunciNfcApp {
    pub current_tab: MainTab,
    pub wallet_state: WalletViewState,
    pub workbench_state: WorkbenchViewState,
    pub diagnostics_state: DiagnosticsViewState,
    repaint_registered: bool,
}

impl Default for KunciNfcApp {
    fn default() -> Self {
        Self {
            current_tab: MainTab::DompetKartu,
            wallet_state: WalletViewState::default(),
            workbench_state: WorkbenchViewState::default(),
            diagnostics_state: DiagnosticsViewState::default(),
            repaint_registered: false,
        }
    }
}

impl KunciNfcApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut app = Self::default();
        app.install_repaint_hook(&cc.egui_ctx);
        app
    }

    fn install_repaint_hook(&mut self, ctx: &egui::Context) {
        if !self.repaint_registered {
            let ctx_clone = ctx.clone();
            if let Ok(mut rt) = global_runtime().lock() {
                rt.repaint_hook = Some(Box::new(move || {
                    ctx_clone.request_repaint();
                }));
            }
            self.repaint_registered = true;
        }
    }

    pub fn switch_tab(&mut self, next_tab: MainTab) {
        if self.current_tab != next_tab {
            self.current_tab = next_tab;
            // Leaving Workbench returns phone antenna to HCE Card Emulation mode automatically.
            if next_tab != MainTab::PindaiDanTulis {
                if let Ok(mut rt) = global_runtime().lock() {
                    if !matches!(rt.mode, NfcOperationMode::IdleHce) {
                        rt.set_mode(NfcOperationMode::IdleHce);
                    }
                }
            }
        }
    }

    pub fn draw_frame(&mut self, ctx: &egui::Context) {
        self.install_repaint_hook(ctx);

        let avail_rect = ctx.screen_rect();
        let viewport = ViewportClass::from_width(avail_rect.width());

        let theme = global_runtime()
            .lock()
            .map(|rt| rt.vault.theme)
            .unwrap_or(ThemePreference::Dark);

        apply_hardware_theme(ctx, theme, viewport);
        let pal = HardwarePalette::for_theme(theme);

        // Keyboard shortcuts Alt+1, Alt+2, Alt+3 for rapid keyboard-only navigation (R-32)
        let mut requested_tab: Option<MainTab> = None;
        ctx.input(|inp| {
            for ev in &inp.events {
                if let egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } = ev
                {
                    if modifiers.alt || inp.modifiers.alt {
                        match key {
                            egui::Key::Num1 => requested_tab = Some(MainTab::DompetKartu),
                            egui::Key::Num2 => requested_tab = Some(MainTab::PindaiDanTulis),
                            egui::Key::Num3 => requested_tab = Some(MainTab::DiagnostikPengaturan),
                            _ => {}
                        }
                    }
                }
            }
        });
        if let Some(tab) = requested_tab {
            self.switch_tab(tab);
        }

        let margin = viewport.outer_margin();

        // Compact Top Header Bar (never steals excessive mobile vertical screen space)
        egui::TopBottomPanel::top("kuncinfc_top_header")
            .frame(
                egui::Frame::none()
                    .fill(pal.bg_surface)
                    .stroke(Stroke::new(1.0_f32, pal.border_strong))
                    .inner_margin(egui::Margin::symmetric(margin, 8.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    draw_kuncinfc_mark(ui, &pal, 34.0);
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("KunciNFC")
                                .size(17.5)
                                .strong()
                                .color(pal.text_primary),
                        );
                        ui.label(
                            RichText::new(self.current_tab.title())
                                .size(12.0)
                                .color(pal.text_secondary),
                        );
                    });

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let toggle_label = match theme {
                            ThemePreference::Light => "Tema: Terang",
                            ThemePreference::Dark => "Tema: Gelap",
                        };
                        let btn = egui::Button::new(
                            RichText::new(toggle_label)
                                .size(13.0)
                                .strong()
                                .color(pal.text_primary),
                        )
                        .fill(pal.bg_recessed)
                        .stroke(Stroke::new(1.2_f32, pal.border_strong))
                        .rounding(Rounding::same(6.0))
                        .min_size(egui::vec2(96.0, 44.0));

                        let resp = ui.add(btn);
                        paint_focus_ring_if_focused(ui, &resp, &pal, 6);
                        if resp.clicked() {
                            if let Ok(mut rt) = global_runtime().lock() {
                                rt.vault.theme = match rt.vault.theme {
                                    ThemePreference::Light => ThemePreference::Dark,
                                    ThemePreference::Dark => ThemePreference::Light,
                                };
                                let _ = rt.persist_vault();
                            }
                        }
                    });
                });
            });

        // Bottom 3-Tab Navigation Bar: reserves height automatically so content is never covered (R-03)
        egui::TopBottomPanel::bottom("kuncinfc_bottom_nav")
            .frame(
                egui::Frame::none()
                    .fill(pal.bg_surface)
                    .stroke(Stroke::new(1.2_f32, pal.border_strong))
                    .inner_margin(egui::Margin::symmetric(margin, 8.0)),
            )
            .show(ctx, |ui| {
                let total_w = ui.available_width();
                let gap = 8.0;
                let tab_w = ((total_w - gap * 2.0) / 3.0).max(80.0);

                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for (tab, short_phone_lbl, full_lbl) in [
                        (MainTab::DompetKartu, "Dompet", "Dompet Kartu"),
                        (MainTab::PindaiDanTulis, "Pindai & Tulis", "Pindai & Tulis"),
                        (
                            MainTab::DiagnostikPengaturan,
                            "Diagnostik",
                            "Diagnostik & Pengaturan",
                        ),
                    ] {
                        let selected = self.current_tab == tab;
                        let lbl = if viewport == ViewportClass::CompactPhone {
                            short_phone_lbl
                        } else {
                            full_lbl
                        };
                        let fill = if selected {
                            pal.accent_copper
                        } else {
                            pal.bg_recessed
                        };
                        let fg = if selected {
                            pal.text_on_accent
                        } else {
                            pal.text_primary
                        };
                        let stroke_c = if selected {
                            pal.accent_copper
                        } else {
                            pal.border_strong
                        };

                        let btn = egui::Button::new(RichText::new(lbl).color(fg).strong().size(13.5))
                            .fill(fill)
                            .stroke(Stroke::new(1.3_f32, stroke_c))
                            .rounding(Rounding::same(6.0))
                            .min_size(egui::vec2(tab_w, 48.0));

                        let resp = ui.add(btn);
                        paint_focus_ring_if_focused(ui, &resp, &pal, 6);
                        if resp.clicked() {
                            self.switch_tab(tab);
                        }
                    }
                });
            });

        // Main Scrollable Content Area with keyboard-safe bottom breathing room
        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(pal.bg_base)
                    .inner_margin(egui::Margin::symmetric(margin, 12.0)),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let max_w = 1080.0f32;
                        if ui.available_width() > max_w {
                            let extra = (ui.available_width() - max_w) * 0.5;
                            egui::Frame::none()
                                .inner_margin(egui::Margin::symmetric(extra, 0.0))
                                .show(ui, |ui| {
                                    self.render_active_tab_body(ui, &pal, viewport);
                                });
                        } else {
                            self.render_active_tab_body(ui, &pal, viewport);
                        }
                        // Extra bottom padding so virtual keyboard on mobile never hides lower inputs.
                        ui.add_space(40.0);
                    });
            });
    }

    fn render_active_tab_body(
        &mut self,
        ui: &mut egui::Ui,
        pal: &HardwarePalette,
        viewport: ViewportClass,
    ) {
        match self.current_tab {
            MainTab::DompetKartu => {
                match render_wallet_tab(ui, pal, viewport, &mut self.wallet_state) {
                    WalletNavAction::None => {}
                    WalletNavAction::GoToScanOriginal => {
                        self.workbench_state.sub_mode = WorkbenchSubMode::ReadOriginal;
                        self.switch_tab(MainTab::PindaiDanTulis);
                    }
                    WalletNavAction::GoToWriteCard(card_id) => {
                        self.workbench_state.sub_mode = WorkbenchSubMode::WriteBackup;
                        self.workbench_state.selected_source_card_id = Some(card_id);
                        self.switch_tab(MainTab::PindaiDanTulis);
                    }
                    WalletNavAction::GoToBackupRestore => {
                        self.switch_tab(MainTab::DiagnostikPengaturan);
                    }
                }
            }
            MainTab::PindaiDanTulis => {
                if render_workbench_tab(ui, pal, &mut self.workbench_state) {
                    self.switch_tab(MainTab::DompetKartu);
                }
            }
            MainTab::DiagnostikPengaturan => {
                render_diagnostics_tab(ui, pal, viewport, &mut self.diagnostics_state);
            }
        }
    }
}

impl eframe::App for KunciNfcApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.draw_frame(ctx);
    }
}

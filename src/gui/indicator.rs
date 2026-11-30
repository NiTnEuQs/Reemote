//! Petite fenêtre affichée sur l'ordinateur contrôlé pendant toute la session.
//! La fermer (ou cliquer « Couper ») met fin immédiatement à la prise de contrôle.

use anyhow::{anyhow, Result};
use eframe::egui::{self, Align, Layout, RichText};

use super::theme;

struct Indicator {
    peer: String,
}

impl eframe::App for Indicator {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::PANEL).inner_margin(egui::Margin::same(18)))
            .show(ctx, |ui| {
                theme::status_dot(ui, theme::WARNING, "Contrôle à distance actif");
                ui.label(RichText::new(format!("{} contrôle cet ordinateur.", self.peer)).strong());
                ui.label(theme::muted("Fermer cette fenêtre coupe la connexion."));
                ui.with_layout(Layout::right_to_left(Align::Max), |ui| {
                    if theme::danger(ui, "Couper la connexion").clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
            });
    }
}

pub fn run(peer: String) -> Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Reemote — contrôle actif")
            .with_inner_size([380.0, 170.0])
            .with_resizable(false)
            .with_always_on_top()
            .with_icon(theme::icon()),
        ..Default::default()
    };
    eframe::run_native(
        "Reemote — contrôle actif",
        options,
        Box::new(move |cc| {
            theme::apply(&cc.egui_ctx);
            Ok(Box::new(Indicator { peer }))
        }),
    )
    .map_err(|e| anyhow!("{e}"))
}

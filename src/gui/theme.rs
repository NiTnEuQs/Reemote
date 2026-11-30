//! Thème sombre moderne et petits composants réutilisables.

use eframe::egui::{
    self, vec2, Color32, CornerRadius, FontId, Frame, Margin, Response, RichText, Sense, Stroke, TextStyle, Ui,
};

pub const BG: Color32 = Color32::from_rgb(0x0E, 0x11, 0x18);
pub const PANEL: Color32 = Color32::from_rgb(0x14, 0x18, 0x22);
pub const CARD: Color32 = Color32::from_rgb(0x1B, 0x20, 0x2D);
pub const CARD_HOVER: Color32 = Color32::from_rgb(0x23, 0x29, 0x39);
pub const BORDER: Color32 = Color32::from_rgb(0x2A, 0x31, 0x42);
pub const TEXT: Color32 = Color32::from_rgb(0xE8, 0xEB, 0xF2);
pub const MUTED: Color32 = Color32::from_rgb(0x8C, 0x95, 0xA8);
pub const ACCENT: Color32 = Color32::from_rgb(0x5B, 0x8C, 0xFF);
pub const ACCENT_DARK: Color32 = Color32::from_rgb(0x3F, 0x6F, 0xE8);
pub const SUCCESS: Color32 = Color32::from_rgb(0x34, 0xD3, 0x99);
pub const WARNING: Color32 = Color32::from_rgb(0xFF, 0xB4, 0x4D);
pub const DANGER: Color32 = Color32::from_rgb(0xF8, 0x5E, 0x5E);

pub fn apply(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = PANEL;
    v.extreme_bg_color = Color32::from_rgb(0x0B, 0x0D, 0x13);
    v.faint_bg_color = CARD;
    v.window_stroke = Stroke::new(1.0, BORDER);
    v.window_corner_radius = CornerRadius::same(14);
    v.menu_corner_radius = CornerRadius::same(10);
    v.selection.bg_fill = ACCENT_DARK;
    v.selection.stroke = Stroke::new(1.0, ACCENT);
    v.hyperlink_color = ACCENT;
    v.override_text_color = Some(TEXT);
    for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.corner_radius = CornerRadius::same(8);
    }
    v.widgets.inactive.weak_bg_fill = CARD_HOVER;
    v.widgets.inactive.bg_fill = CARD_HOVER;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(0x2C, 0x34, 0x47);
    v.widgets.hovered.bg_fill = Color32::from_rgb(0x2C, 0x34, 0x47);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, ACCENT);
    v.widgets.active.weak_bg_fill = ACCENT_DARK;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
    ctx.set_visuals(v);

    ctx.style_mut(|s| {
        s.spacing.item_spacing = vec2(10.0, 10.0);
        s.spacing.button_padding = vec2(14.0, 8.0);
        s.spacing.interact_size.y = 30.0;
        s.text_styles.insert(TextStyle::Heading, FontId::proportional(26.0));
        s.text_styles.insert(TextStyle::Body, FontId::proportional(15.0));
        s.text_styles.insert(TextStyle::Button, FontId::proportional(15.0));
        s.text_styles.insert(TextStyle::Small, FontId::proportional(12.5));
    });
    // Ctrl/Cmd +/- doivent aller à l'ordinateur distant, pas zoomer l'interface.
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
}

pub fn card() -> Frame {
    Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::same(18))
}

pub fn primary(ui: &mut Ui, text: &str) -> Response {
    ui.add(
        egui::Button::new(RichText::new(text).color(Color32::WHITE).strong())
            .fill(ACCENT)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(9)),
    )
}

pub fn danger(ui: &mut Ui, text: &str) -> Response {
    ui.add(
        egui::Button::new(RichText::new(text).color(Color32::WHITE).strong())
            .fill(DANGER)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(9)),
    )
}

pub fn secondary(ui: &mut Ui, text: &str) -> Response {
    ui.add(egui::Button::new(RichText::new(text).color(TEXT)).corner_radius(CornerRadius::same(9)))
}

pub fn muted(text: impl Into<String>) -> RichText {
    RichText::new(text).color(MUTED)
}

pub fn title(text: impl Into<String>) -> RichText {
    RichText::new(text).size(17.0).strong().color(TEXT)
}

/// Pastille de couleur + texte (état).
pub fn status_dot(ui: &mut Ui, color: Color32, text: &str) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
        ui.painter().circle_filled(rect.center(), 5.0, color);
        ui.label(RichText::new(text).color(color));
    });
}

/// Interrupteur animé, façon réglages de téléphone.
pub fn toggle(ui: &mut Ui, on: &mut bool, enabled: bool) -> Response {
    let size = vec2(46.0, 26.0);
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, mut resp) = ui.allocate_exact_size(size, sense);
    if enabled && resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    if ui.is_rect_visible(rect) {
        let t = ui.ctx().animate_bool(resp.id, *on);
        let off = Color32::from_rgb(0x3A, 0x42, 0x55);
        let mut bg = lerp_color(off, ACCENT, t);
        if !enabled {
            bg = bg.gamma_multiply(0.45);
        }
        let r = rect.height() / 2.0;
        ui.painter().rect_filled(rect, CornerRadius::same(r as u8), bg);
        let x = egui::lerp((rect.left() + r)..=(rect.right() - r), t);
        ui.painter().circle_filled(egui::pos2(x, rect.center().y), r - 3.0, Color32::WHITE);
    }
    if enabled {
        resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    resp
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

/// Icône brute (RGBA 64×64) pour la barre système.
pub fn icon_rgba() -> Vec<u8> {
    include_bytes!("../../assets/icon-64.rgba").to_vec()
}

pub fn icon() -> egui::IconData {
    egui::IconData { rgba: include_bytes!("../../assets/icon-64.rgba").to_vec(), width: 64, height: 64 }
}

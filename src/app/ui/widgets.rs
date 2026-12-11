use super::*;

pub(in crate::app) const MENU_TEXT: Color32 = Color32::from_rgb(235, 235, 235);
pub(in crate::app) const MENU_MUTED: Color32 = Color32::from_rgb(140, 140, 140);
pub(in crate::app) fn menu_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(Color32::from_rgb(24, 24, 24))
        .stroke(egui::Stroke::new(1., Color32::from_rgb(42, 42, 42)))
        .corner_radius(8)
}
pub(in crate::app) fn menu_style(ui: &mut egui::Ui) {
    ui.spacing_mut().item_spacing = egui::vec2(8., 6.);
    ui.spacing_mut().button_padding = egui::vec2(10., 7.);
    let visuals = ui.visuals_mut();
    visuals.override_text_color = Some(MENU_TEXT);
    visuals.selection.bg_fill = Color32::from_rgb(60, 60, 60);
    visuals.selection.stroke = egui::Stroke::new(1., Color32::from_rgb(200, 200, 200));
    visuals.widgets.inactive.bg_fill = Color32::from_rgb(32, 32, 32);
    visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(32, 32, 32);
    visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1., Color32::from_rgb(48, 48, 48));
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(44, 44, 44);
    visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(44, 44, 44);
    visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1., Color32::from_rgb(100, 100, 100));
    visuals.widgets.active.bg_fill = Color32::from_rgb(52, 52, 52);
    visuals.widgets.active.weak_bg_fill = Color32::from_rgb(52, 52, 52);
    visuals.extreme_bg_color = Color32::from_rgb(18, 18, 18);
}
pub(in crate::app) fn menu_primary(label: &str, width: f32) -> egui::Button<'_> {
    egui::Button::new(
        RichText::new(label)
            .strong()
            .color(Color32::from_rgb(240, 240, 240)),
    )
    .fill(Color32::from_rgb(45, 45, 45))
    .stroke(egui::Stroke::new(1., Color32::from_rgb(80, 80, 80)))
    .min_size(egui::vec2(width, 40.))
    .wrap()
}
pub(in crate::app) fn menu_edit(
    ui: &mut egui::Ui,
    id: &'static str,
    text: &mut String,
    label: &str,
    hint: &str,
    secret: bool,
) -> egui::Response {
    ui.label(RichText::new(label).size(12.).color(MENU_MUTED));
    let limit = match id {
        "login-username" => 256,
        "login-cookie-session" | "login-cookie-csrf" => 16384,
        "login-cookie-import" => 65536,
        "login-cookie-file" => 32768,
        _ => usize::MAX,
    };
    ui.add_sized(
        [ui.available_width(), 36.],
        egui::TextEdit::singleline(text)
            .id(egui::Id::unique(id))
            .password(secret)
            .hint_text(hint)
            .char_limit(limit)
            .margin(egui::vec2(10., 9.)),
    )
}
pub(in crate::app) fn paint_menu_background(painter: &egui::Painter, rect: egui::Rect) {
    painter.rect_filled(rect, 0., Color32::from_rgb(18, 18, 18));
}
// HeroSelect's logical pixel geometry, independent of the egui widget layout.

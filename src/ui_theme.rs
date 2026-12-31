use eframe::egui;

pub const ACCENT: egui::Color32 = egui::Color32::from_rgb(97, 219, 233);
pub const OK: egui::Color32 = egui::Color32::from_rgb(92, 214, 160);
pub const WARN: egui::Color32 = egui::Color32::from_rgb(255, 200, 100);
pub const ERR: egui::Color32 = egui::Color32::from_rgb(255, 107, 107);
pub const SURFACE: egui::Color32 = egui::Color32::from_rgb(21, 28, 43);
pub const SURFACE2: egui::Color32 = egui::Color32::from_rgb(36, 47, 68);

pub fn apply(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.dark_mode = true;
    v.override_text_color = Some(egui::Color32::from_rgb(230, 232, 240));
    v.widgets.noninteractive.bg_fill = SURFACE;
    v.widgets.inactive.bg_fill = SURFACE2;
    v.widgets.hovered.bg_fill = egui::Color32::from_rgb(48, 52, 68);
    v.widgets.active.bg_fill = egui::Color32::from_rgb(58, 72, 110);
    v.selection.bg_fill = egui::Color32::from_rgb(36, 87, 111);
    for w in [
        &mut v.widgets.inactive,
        &mut v.widgets.active,
        &mut v.widgets.hovered,
        &mut v.widgets.open,
    ] {
        w.weak_bg_fill = w.bg_fill;
        w.corner_radius = egui::CornerRadius::same(8);
        w.bg_stroke = egui::Stroke::NONE;
    }
    v.window_fill = SURFACE;
    v.panel_fill = egui::Color32::from_rgb(18, 18, 24);
    v.faint_bg_color = SURFACE2;
    v.hyperlink_color = ACCENT;
    v.warn_fg_color = WARN;
    v.error_fg_color = ERR;
    ctx.set_visuals(v);
    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(10.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 6.0);
    style.spacing.indent = 18.0;
    style.visuals.window_corner_radius = egui::CornerRadius::same(8);
    style.spacing.interact_size.y = 30.;
    style
        .text_styles
        .insert(egui::TextStyle::Body, egui::FontId::proportional(15.));
    style
        .text_styles
        .insert(egui::TextStyle::Button, egui::FontId::proportional(14.));
    style
        .text_styles
        .insert(egui::TextStyle::Small, egui::FontId::proportional(13.));
    ctx.set_style(style);
}

pub fn state_color(state: &str) -> egui::Color32 {
    match state {
        "uploading" | "installing" => ACCENT,
        "done" => OK,
        "error" => ERR,
        "paused" => WARN,
        _ => egui::Color32::GRAY,
    }
}

pub fn progress_bar(ui: &mut egui::Ui, frac: f32, label: &str) {
    let frac = frac.clamp(0.0, 1.0);
    ui.horizontal(|ui| {
        ui.add(
            egui::ProgressBar::new(frac)
                .text(label)
                .fill(ACCENT)
                .animate(frac > 0.0 && frac < 1.0),
        );
    });
}

pub fn primary_button(ui: &mut egui::Ui, label: &str, enabled: bool) -> bool {
    ui.add_enabled(
        enabled,
        egui::Button::new(
            egui::RichText::new(label)
                .strong()
                .color(egui::Color32::from_rgb(10, 22, 32)),
        )
        .fill(ACCENT)
        .min_size(egui::vec2(0., 38.)),
    )
    .clicked()
}

pub fn outline_button(ui: &mut egui::Ui, label: &str) -> bool {
    let clicked = ui
        .add(
            egui::Button::new(egui::RichText::new(label).color(ACCENT))
                .fill(SURFACE2)
                .stroke(egui::Stroke::new(
                    1.2_f32,
                    egui::Color32::from_rgb(55, 80, 110),
                ))
                .min_size(egui::vec2(0., 34.)),
        )
        .clicked();
    clicked
}

pub fn draw_logo(ui: &mut egui::Ui, size: f32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, size * 0.28, ACCENT);
    for i in 0..3 {
        let o = rect.left_top() + egui::vec2(size * 0.2 + i as f32 * size * 0.19, size * 0.7);
        painter.line_segment(
            [o, o + egui::vec2(size * 0.19, -size * 0.38)],
            (size * 0.08, SURFACE),
        );
    }
}

pub fn section_heading(ui: &mut egui::Ui, title: &str, subtitle: Option<&str>) {
    ui.vertical(|ui| {
        ui.label(egui::RichText::new(title).size(18.0).strong());
        if let Some(s) = subtitle {
            ui.label(egui::RichText::new(s).small().weak());
        }
    });
    ui.add_space(4.0);
}

//! Look and feel: colours, fonts, and the few shared widgets (cards, pills, chips).

use eframe::egui::{self, Color32, RichText, Stroke};

pub const RED: Color32 = Color32::from_rgb(240, 84, 84);
pub const AMBER: Color32 = Color32::from_rgb(245, 181, 61);
pub const GREEN: Color32 = Color32::from_rgb(63, 200, 135);
pub const ACCENT: Color32 = Color32::from_rgb(38, 198, 176);
pub const MUTED: Color32 = Color32::from_rgb(138, 147, 165);
pub const TEXT: Color32 = Color32::from_rgb(226, 230, 238);
pub const PAGE: Color32 = Color32::from_rgb(12, 14, 18);
pub const CARD: Color32 = Color32::from_rgb(21, 24, 31);
pub const CARD_EDGE: Color32 = Color32::from_rgb(36, 41, 52);
pub const HIGHLIGHT: Color32 = Color32::from_rgb(255, 214, 102);

pub fn apply(ctx: &egui::Context) {
    // The system UI font, when it is there, instead of the built-in one.
    let mut fonts = egui::FontDefinitions::default();
    for path in ["C:\\Windows\\Fonts\\segoeui.ttf", "/System/Library/Fonts/Supplemental/Arial.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"] {
        if let Ok(bytes) = std::fs::read(path) {
            fonts.font_data.insert("system".to_owned(), egui::FontData::from_owned(bytes));
            if let Some(f) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
                f.insert(0, "system".to_owned());
            }
            break;
        }
    }
    ctx.set_fonts(fonts);

    let mut v = egui::Visuals::dark();
    v.override_text_color = Some(TEXT);
    v.panel_fill = PAGE;
    v.window_fill = CARD;
    v.extreme_bg_color = Color32::from_rgb(8, 9, 12);
    v.faint_bg_color = Color32::from_rgb(27, 31, 40);
    v.selection.bg_fill = Color32::from_rgb(22, 110, 100);
    v.selection.stroke = Stroke::new(1.0_f32, ACCENT);
    v.hyperlink_color = ACCENT;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, CARD_EDGE);
    v.widgets.noninteractive.rounding = 8.0.into();
    v.widgets.inactive.weak_bg_fill = Color32::from_rgb(33, 38, 49);
    v.widgets.inactive.bg_fill = Color32::from_rgb(45, 51, 65);
    v.widgets.inactive.rounding = 7.0.into();
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(44, 51, 66);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(70, 80, 100));
    v.widgets.hovered.rounding = 7.0.into();
    v.widgets.active.weak_bg_fill = Color32::from_rgb(22, 110, 100);
    v.widgets.active.rounding = 7.0.into();
    v.widgets.open.rounding = 7.0.into();
    v.window_rounding = 10.0.into();
    ctx.set_visuals(v);

    let mut style = (*ctx.style()).clone();
    for (ts, font) in style.text_styles.iter_mut() {
        font.size = match ts {
            egui::TextStyle::Heading => 21.0,
            egui::TextStyle::Small => 12.0,
            egui::TextStyle::Monospace => 13.0,
            _ => 14.5,
        };
    }
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(10.0, 4.0);
    style.spacing.interact_size.y = 24.0;
    style.spacing.scroll = egui::style::ScrollStyle::solid();
    // Text is only selectable where that is asked for (evidence lines, chat replies).
    style.interaction.selectable_labels = false;
    ctx.set_style(style);
}

/// A titled panel. Everything on the page sits in one of these.
pub fn card<R>(ui: &mut egui::Ui, title: &str, subtitle: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let r = egui::Frame::none()
        .fill(CARD)
        .stroke(Stroke::new(1.0_f32, CARD_EDGE))
        .rounding(12.0)
        .inner_margin(egui::Margin::symmetric(18.0, 14.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(title).size(18.0).strong());
                if !subtitle.is_empty() {
                    ui.add_space(6.0);
                    ui.label(RichText::new(subtitle).color(MUTED).small());
                }
            });
            ui.add_space(6.0);
            add(ui)
        })
        .inner;
    ui.add_space(12.0);
    r
}

/// A rounded status label.
pub fn pill(ui: &mut egui::Ui, text: &str, colour: Color32) {
    egui::Frame::none()
        .fill(colour.gamma_multiply(0.18))
        .stroke(Stroke::new(1.0_f32, colour.gamma_multiply(0.7)))
        .rounding(20.0)
        .inner_margin(egui::Margin::symmetric(9.0, 2.0))
        .show(ui, |ui| {
            ui.label(RichText::new(text).small().strong().color(colour));
        });
}

/// A colour swatch with a caption, for legends.
pub fn chip(ui: &mut egui::Ui, colour: Color32, text: &str) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(11.0, 11.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, 3.0, colour);
    ui.label(RichText::new(text).small().color(MUTED));
    ui.add_space(4.0);
}

/// One button of a segmented control. Returns true when clicked.
pub fn segment(ui: &mut egui::Ui, selected: bool, text: &str) -> bool {
    let (fill, colour) = if selected { (ACCENT.gamma_multiply(0.25), ACCENT) } else { (Color32::from_rgb(33, 38, 49), MUTED) };
    ui.add(egui::Button::new(RichText::new(text).color(colour).strong()).fill(fill).rounding(7.0)).clicked()
}

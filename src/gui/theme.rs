//! Visual identity for GameVeil: palette, fonts and egui style setup.

use std::sync::Arc;

use eframe::egui::{
    self, Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke,
    TextStyle, Visuals,
};

// ---------------------------------------------------------------------------
// Palette
// ---------------------------------------------------------------------------

pub const BG: Color32 = Color32::from_rgb(0x0B, 0x0E, 0x14);
pub const SIDEBAR: Color32 = Color32::from_rgb(0x0D, 0x10, 0x17);
pub const CARD: Color32 = Color32::from_rgb(0x13, 0x18, 0x22);
pub const CARD_ALT: Color32 = Color32::from_rgb(0x1A, 0x21, 0x30);
pub const CARD_HOVER: Color32 = Color32::from_rgb(0x1E, 0x27, 0x38);
pub const FIELD: Color32 = Color32::from_rgb(0x0D, 0x12, 0x1B);
pub const BORDER: Color32 = Color32::from_rgb(0x23, 0x2B, 0x3C);
pub const BORDER_SOFT: Color32 = Color32::from_rgb(0x1A, 0x21, 0x30);
pub const BORDER_LIGHT: Color32 = Color32::from_rgb(0x34, 0x40, 0x58);

pub const TEXT: Color32 = Color32::from_rgb(0xEE, 0xF2, 0xF7);
pub const TEXT_SOFT: Color32 = Color32::from_rgb(0xC3, 0xCD, 0xDB);
pub const MUTED: Color32 = Color32::from_rgb(0x89, 0x95, 0xAA);
pub const FAINT: Color32 = Color32::from_rgb(0x5C, 0x68, 0x7D);

pub const ACCENT: Color32 = Color32::from_rgb(0x34, 0xD7, 0x7F);
pub const ACCENT_HOVER: Color32 = Color32::from_rgb(0x55, 0xE5, 0x97);
pub const ACCENT_DIM: Color32 = Color32::from_rgb(0x14, 0x3B, 0x29);
pub const ACCENT_TEXT: Color32 = Color32::from_rgb(0x06, 0x1A, 0x0F);

pub const DANGER: Color32 = Color32::from_rgb(0xF8, 0x71, 0x71);
pub const DANGER_BG: Color32 = Color32::from_rgb(0x3A, 0x18, 0x1D);
pub const WARN: Color32 = Color32::from_rgb(0xFB, 0xBF, 0x24);
pub const WARN_BG: Color32 = Color32::from_rgb(0x33, 0x29, 0x12);
pub const INFO: Color32 = Color32::from_rgb(0x60, 0xA5, 0xFA);

// Discord-style preview colours (close to Discord's dark theme).
pub const PREVIEW_BG: Color32 = Color32::from_rgb(0x11, 0x12, 0x15);
pub const PREVIEW_BORDER: Color32 = Color32::from_rgb(0x25, 0x27, 0x2D);
pub const PREVIEW_TITLE: Color32 = Color32::from_rgb(0xF2, 0xF3, 0xF5);
pub const PREVIEW_TEXT: Color32 = Color32::from_rgb(0xDB, 0xDE, 0xE1);
pub const PREVIEW_MUTED: Color32 = Color32::from_rgb(0xB5, 0xBA, 0xC1);
pub const PREVIEW_BUTTON: Color32 = Color32::from_rgb(0x2B, 0x2D, 0x31);
pub const PREVIEW_BUTTON_BORDER: Color32 = Color32::from_rgb(0x3F, 0x42, 0x48);

// ---------------------------------------------------------------------------
// Fonts
// ---------------------------------------------------------------------------

const INTER_REGULAR: &[u8] = include_bytes!("../../assets/fonts/Inter-Regular.ttf");
const INTER_MEDIUM: &[u8] = include_bytes!("../../assets/fonts/Inter-Medium.ttf");
const INTER_SEMIBOLD: &[u8] = include_bytes!("../../assets/fonts/Inter-SemiBold.ttf");
const INTER_BOLD: &[u8] = include_bytes!("../../assets/fonts/Inter-Bold.ttf");
const JETBRAINS_REGULAR: &[u8] = include_bytes!("../../assets/fonts/JetBrainsMono-Regular.ttf");
const JETBRAINS_SEMIBOLD: &[u8] = include_bytes!("../../assets/fonts/JetBrainsMono-SemiBold.ttf");

pub const FAMILY_MEDIUM: &str = "GameVeil Medium";
pub const FAMILY_SEMIBOLD: &str = "GameVeil SemiBold";
pub const FAMILY_BOLD: &str = "GameVeil Bold";
pub const FAMILY_MONO_SEMIBOLD: &str = "GameVeil Mono SemiBold";

/// Regular text at `size`.
pub fn regular(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

/// Medium weight text at `size`.
pub fn medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(Arc::from(FAMILY_MEDIUM)))
}

/// Semi-bold text at `size`.
pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(Arc::from(FAMILY_SEMIBOLD)))
}

/// Bold text at `size`.
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(Arc::from(FAMILY_BOLD)))
}

/// Monospace text at `size`.
pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

/// Register fonts and install the GameVeil style on `ctx`.
pub fn setup(ctx: &Context) {
    install_fonts(ctx);
    install_style(ctx);
}

fn install_fonts(ctx: &Context) {
    let mut fonts = FontDefinitions::default();

    let fallback_proportional = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let fallback_monospace = fonts
        .families
        .get(&FontFamily::Monospace)
        .cloned()
        .unwrap_or_default();

    let mut add = |name: &str, bytes: &'static [u8]| {
        fonts
            .font_data
            .insert(name.to_owned(), Arc::new(FontData::from_static(bytes)));
    };
    add("gv-inter-regular", INTER_REGULAR);
    add("gv-inter-medium", INTER_MEDIUM);
    add("gv-inter-semibold", INTER_SEMIBOLD);
    add("gv-inter-bold", INTER_BOLD);
    add("gv-jb-regular", JETBRAINS_REGULAR);
    add("gv-jb-semibold", JETBRAINS_SEMIBOLD);

    let proportional = fonts.families.entry(FontFamily::Proportional).or_default();
    let mut new_prop = vec![
        "gv-inter-regular".to_owned(),
        "gv-inter-medium".to_owned(),
        "gv-inter-semibold".to_owned(),
        "gv-inter-bold".to_owned(),
    ];
    new_prop.extend(fallback_proportional.iter().cloned());
    *proportional = new_prop;

    let monospace = fonts.families.entry(FontFamily::Monospace).or_default();
    let mut new_mono = vec!["gv-jb-regular".to_owned(), "gv-jb-semibold".to_owned()];
    new_mono.extend(fallback_monospace.iter().cloned());
    *monospace = new_mono;

    let mut family = |name: &str, primary: &str, fallback: &[String]| {
        let mut list = vec![primary.to_owned()];
        list.extend(fallback.iter().cloned());
        fonts
            .families
            .insert(FontFamily::Name(Arc::from(name)), list);
    };
    family(FAMILY_MEDIUM, "gv-inter-medium", &fallback_proportional);
    family(FAMILY_SEMIBOLD, "gv-inter-semibold", &fallback_proportional);
    family(FAMILY_BOLD, "gv-inter-bold", &fallback_proportional);
    family(FAMILY_MONO_SEMIBOLD, "gv-jb-semibold", &fallback_monospace);

    ctx.set_fonts(fonts);
}

fn install_style(ctx: &Context) {
    let mut style = (*ctx.style()).clone();

    style.text_styles = [
        (TextStyle::Small, regular(11.5)),
        (TextStyle::Body, regular(14.0)),
        (TextStyle::Button, medium(14.0)),
        (TextStyle::Heading, semibold(22.0)),
        (TextStyle::Monospace, mono(13.0)),
    ]
    .into();

    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 8.0);
    style.spacing.interact_size = egui::vec2(40.0, 36.0);
    style.spacing.window_margin = egui::Margin::same(0);
    style.spacing.menu_margin = egui::Margin::same(8);
    style.spacing.scroll.bar_width = 7.0;
    style.spacing.scroll.floating = true;
    style.spacing.scroll.bar_inner_margin = 3.0;
    style.spacing.scroll.bar_outer_margin = 2.0;

    let mut visuals = Visuals::dark();
    visuals.panel_fill = BG;
    visuals.window_fill = CARD;
    visuals.window_stroke = Stroke::new(1.0_f32, BORDER);
    visuals.window_corner_radius = CornerRadius::same(18);
    visuals.window_shadow = egui::Shadow {
        offset: [0, 12],
        blur: 40,
        spread: 0,
        color: Color32::from_black_alpha(140),
    };
    visuals.popup_shadow = visuals.window_shadow;
    visuals.menu_corner_radius = CornerRadius::same(10);
    visuals.extreme_bg_color = FIELD;
    visuals.faint_bg_color = CARD_ALT;
    visuals.code_bg_color = FIELD;
    visuals.hyperlink_color = ACCENT;
    visuals.warn_fg_color = WARN;
    visuals.error_fg_color = DANGER;
    visuals.override_text_color = Some(TEXT);
    visuals.selection.bg_fill = ACCENT_DIM;
    visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.text_cursor.stroke = Stroke::new(2.0_f32, ACCENT);
    visuals.resize_corner_size = 0.0;

    // Non-interactive (labels, cards).
    visuals.widgets.noninteractive.bg_fill = CARD;
    visuals.widgets.noninteractive.weak_bg_fill = CARD;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(10);

    // Inactive inputs.
    visuals.widgets.inactive.bg_fill = FIELD;
    visuals.widgets.inactive.weak_bg_fill = FIELD;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_SOFT);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(10);
    visuals.widgets.inactive.expansion = 0.0;

    // Hovered inputs.
    visuals.widgets.hovered.bg_fill = CARD_ALT;
    visuals.widgets.hovered.weak_bg_fill = CARD_ALT;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, BORDER_LIGHT);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(10);
    visuals.widgets.hovered.expansion = 0.0;

    // Active / focused inputs.
    visuals.widgets.active.bg_fill = FIELD;
    visuals.widgets.active.weak_bg_fill = FIELD;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, TEXT);
    visuals.widgets.active.corner_radius = CornerRadius::same(10);
    visuals.widgets.active.expansion = 0.0;

    // Open (e.g. combo boxes).
    visuals.widgets.open.bg_fill = CARD_ALT;
    visuals.widgets.open.weak_bg_fill = CARD_ALT;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, BORDER_LIGHT);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, TEXT);
    visuals.widgets.open.corner_radius = CornerRadius::same(10);
    visuals.widgets.open.expansion = 0.0;

    style.visuals = visuals;
    ctx.set_style(style);
}

/// Add a very subtle pair of coloured light blooms to the main panel
/// background. Call before adding foreground widgets.
pub fn paint_ambient(ui: &egui::Ui) {
    let rect = ui.max_rect();
    let painter = ui.painter();
    let accent_center = egui::pos2(rect.right() - 40.0, rect.top() + 10.0);
    for (i, radius) in [340.0_f32, 260.0, 180.0, 100.0].into_iter().enumerate() {
        let alpha = 3 + (i as u8) * 2;
        painter.circle_filled(
            accent_center,
            radius,
            Color32::from_rgba_unmultiplied(ACCENT.r(), ACCENT.g(), ACCENT.b(), alpha),
        );
    }
    let violet_center = egui::pos2(rect.left() + 120.0, rect.bottom() - 20.0);
    for (i, radius) in [300.0_f32, 210.0, 120.0].into_iter().enumerate() {
        let alpha = 2 + (i as u8) * 2;
        painter.circle_filled(
            violet_center,
            radius,
            Color32::from_rgba_unmultiplied(0x6D, 0x5A, 0xE8, alpha),
        );
    }
}

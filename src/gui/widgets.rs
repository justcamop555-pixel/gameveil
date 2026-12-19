//! Small custom-painted widgets shared by the GameVeil screens.

use std::hash::Hash;

use eframe::egui::{
    Align, Align2, Color32, CornerRadius, CursorIcon, FontId, Frame, Label, Layout, Margin,
    Painter, Pos2, Rect, Response, RichText, Sense, Stroke, StrokeKind, TextEdit, Ui, pos2, vec2,
};

use super::theme::*;

// ---------------------------------------------------------------------------
// Text / colour helpers
// ---------------------------------------------------------------------------

/// First letters of up to two words, e.g. "Visual Studio Code" -> "VS".
pub fn monogram(text: &str) -> String {
    let mut letters = text
        .split_whitespace()
        .filter_map(|word| word.chars().find(|c| c.is_alphanumeric()))
        .take(2)
        .flat_map(char::to_uppercase)
        .collect::<String>();
    if letters.is_empty() {
        letters = "G".into();
    }
    letters
}

/// Deterministic, readable accent colour for a seed string.
pub fn seed_color(seed: &str) -> Color32 {
    const COLORS: [Color32; 8] = [
        Color32::from_rgb(0x36, 0x5C, 0xD6),
        Color32::from_rgb(0x6C, 0x48, 0xD8),
        Color32::from_rgb(0xC0, 0x47, 0x72),
        Color32::from_rgb(0xBF, 0x63, 0x32),
        Color32::from_rgb(0x1D, 0x8A, 0x64),
        Color32::from_rgb(0x20, 0x82, 0xA6),
        Color32::from_rgb(0x96, 0x78, 0x24),
        Color32::from_rgb(0x8A, 0x4E, 0xD6),
    ];
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in seed.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    COLORS[(hash as usize) % COLORS.len()]
}

/// Shorten `text` with an ellipsis so it fits into `max_width` pixels.
pub fn ellipsize(painter: &Painter, text: &str, font: FontId, max_width: f32) -> String {
    if max_width <= 0.0 {
        return String::new();
    }
    let full_width = painter
        .layout_no_wrap(text.to_owned(), font.clone(), Color32::WHITE)
        .size()
        .x;
    if full_width <= max_width {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut low = 0usize;
    let mut high = chars.len();
    while low < high {
        let mid = (low + high).div_ceil(2);
        let mut candidate: String = chars[..mid].iter().collect();
        candidate.push('…');
        let width = painter
            .layout_no_wrap(candidate, font.clone(), Color32::WHITE)
            .size()
            .x;
        if width <= max_width {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    let mut out: String = chars[..low].iter().collect();
    out.push('…');
    out
}

/// Paint a single line of text, truncating with an ellipsis if needed.
#[allow(clippy::too_many_arguments)]
pub fn paint_ellipsized(
    painter: &Painter,
    pos: Pos2,
    anchor: Align2,
    text: &str,
    font: FontId,
    color: Color32,
    max_width: f32,
) {
    let fitted = ellipsize(painter, text, font.clone(), max_width);
    painter.text(pos, anchor, fitted, font, color);
}

/// Draw a status dot with a soft halo.
pub fn paint_dot(painter: &Painter, center: Pos2, radius: f32, color: Color32) {
    painter.circle_filled(
        center,
        radius + 4.0,
        Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 28),
    );
    painter.circle_filled(center, radius, color);
}

// ---------------------------------------------------------------------------
// Buttons
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    Primary,
    Secondary,
    Ghost,
    Dark,
    Danger,
    DangerGhost,
    Link,
}

fn button_colors(
    kind: ButtonKind,
    hovered: bool,
    pressed: bool,
    enabled: bool,
) -> (Color32, Color32, Color32) {
    let (fill, stroke, text) = match kind {
        ButtonKind::Primary => {
            let fill = if pressed {
                ACCENT
            } else if hovered {
                ACCENT_HOVER
            } else {
                ACCENT
            };
            (fill, Color32::TRANSPARENT, ACCENT_TEXT)
        }
        ButtonKind::Secondary => {
            let fill = if hovered { CARD_HOVER } else { CARD_ALT };
            (fill, BORDER_LIGHT, TEXT)
        }
        ButtonKind::Ghost => {
            let fill = if hovered {
                CARD_ALT
            } else {
                Color32::TRANSPARENT
            };
            (
                fill,
                Color32::TRANSPARENT,
                if hovered { TEXT } else { TEXT_SOFT },
            )
        }
        ButtonKind::Dark => {
            let fill = if hovered { CARD_ALT } else { FIELD };
            (fill, if hovered { BORDER_LIGHT } else { BORDER }, TEXT_SOFT)
        }
        ButtonKind::Danger => {
            let fill = if hovered {
                Color32::from_rgb(0xE5, 0x4B, 0x54)
            } else {
                Color32::from_rgb(0xD9, 0x3D, 0x47)
            };
            (fill, Color32::TRANSPARENT, Color32::WHITE)
        }
        ButtonKind::DangerGhost => {
            let fill = if hovered {
                DANGER_BG
            } else {
                Color32::TRANSPARENT
            };
            (
                fill,
                if hovered {
                    DANGER.gamma_multiply(0.6)
                } else {
                    Color32::from_rgb(0x4A, 0x24, 0x2A)
                },
                DANGER,
            )
        }
        ButtonKind::Link => {
            let fill = Color32::TRANSPARENT;
            (
                fill,
                Color32::TRANSPARENT,
                if hovered { ACCENT_HOVER } else { ACCENT },
            )
        }
    };
    if enabled {
        (fill, stroke, text)
    } else {
        match kind {
            ButtonKind::Primary => (
                ACCENT.gamma_multiply(0.28),
                Color32::TRANSPARENT,
                Color32::from_rgba_unmultiplied(0x06, 0x1A, 0x0F, 140),
            ),
            ButtonKind::Danger => (
                Color32::from_rgb(0xD9, 0x3D, 0x47).gamma_multiply(0.35),
                Color32::TRANSPARENT,
                Color32::from_white_alpha(120),
            ),
            ButtonKind::Link => (fill, stroke, FAINT),
            _ => (
                fill.gamma_multiply(0.55),
                stroke.gamma_multiply(0.55),
                FAINT,
            ),
        }
    }
}

/// Flexible button. `width` forces a minimum width; buttons grow with text.
#[allow(clippy::too_many_arguments)]
pub fn button_ex(
    ui: &mut Ui,
    label: &str,
    kind: ButtonKind,
    enabled: bool,
    width: Option<f32>,
    height: f32,
    font: FontId,
    padding_x: f32,
) -> Response {
    let painter = ui.painter().clone();
    let text_color = button_colors(kind, false, false, enabled).2;
    let galley = painter.layout_no_wrap(label.to_owned(), font.clone(), text_color);
    let mut size = vec2(galley.size().x + padding_x * 2.0, height);
    if let Some(min_width) = width {
        size.x = size.x.max(min_width);
    }
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    let hovered = enabled && response.hovered();
    let pressed = enabled && response.is_pointer_button_down_on();
    let (fill, stroke, text_color) = button_colors(kind, hovered, pressed, enabled);
    let radius = if kind == ButtonKind::Link { 6 } else { 10 };
    if fill != Color32::TRANSPARENT {
        painter.rect_filled(rect, CornerRadius::same(radius), fill);
    }
    if stroke != Color32::TRANSPARENT {
        painter.rect_stroke(
            rect,
            CornerRadius::same(radius),
            Stroke::new(1.0_f32, stroke),
            StrokeKind::Inside,
        );
    }
    if kind == ButtonKind::Link && hovered {
        let y = rect.center().y + galley.size().y * 0.5 + 1.0;
        painter.line_segment(
            [
                pos2(rect.center().x - galley.size().x / 2.0, y),
                pos2(rect.center().x + galley.size().x / 2.0, y),
            ],
            Stroke::new(1.0_f32, text_color),
        );
    }
    let text_pos = rect.center() - galley.size() * 0.5;
    painter.galley(text_pos, galley, text_color);
    if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

/// Standard 38px button sized to its label.
pub fn button(ui: &mut Ui, label: &str, kind: ButtonKind, enabled: bool) -> Response {
    button_ex(ui, label, kind, enabled, None, 38.0, semibold(13.5), 16.0)
}

/// Compact 28px button for quick chips and secondary row actions.
pub fn button_small(ui: &mut Ui, label: &str, kind: ButtonKind, enabled: bool) -> Response {
    button_ex(ui, label, kind, enabled, None, 28.0, medium(12.5), 11.0)
}

/// A square remove (×) icon button.
pub fn remove_button(ui: &mut Ui) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
    let hovered = response.hovered();
    let painter = ui.painter();
    if hovered {
        painter.rect_filled(rect, CornerRadius::same(8), DANGER_BG);
    }
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        "×",
        semibold(17.0),
        if hovered { DANGER } else { MUTED },
    );
    response.on_hover_cursor(CursorIcon::PointingHand)
}

// ---------------------------------------------------------------------------
// Segmented control
// ---------------------------------------------------------------------------

/// A pill-style segmented control. Returns true when the selection changed.
pub fn segmented(ui: &mut Ui, options: &[&str], selected: &mut usize, full_width: bool) -> bool {
    let mut changed = false;
    let selected_before = *selected;
    let frame = Frame::new()
        .fill(FIELD)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .corner_radius(11)
        .inner_margin(Margin::same(3));
    frame.show(ui, |ui| {
        let gap = 3.0;
        let n = options.len().max(1);
        let seg_width = if full_width {
            ((ui.available_width() - gap * (n as f32 - 1.0)) / n as f32).max(48.0)
        } else {
            options
                .iter()
                .map(|opt| {
                    ui.painter()
                        .layout_no_wrap((*opt).to_owned(), semibold(12.5), TEXT)
                        .size()
                        .x
                        + 26.0
                })
                .fold(64.0_f32, f32::max)
        };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (index, option) in options.iter().enumerate() {
                let (rect, response) =
                    ui.allocate_exact_size(vec2(seg_width, 30.0), Sense::click());
                let active = index == *selected;
                let hovered = response.hovered();
                let painter = ui.painter();
                let fill = if active {
                    Color32::from_rgb(0x2A, 0x36, 0x4D)
                } else if hovered {
                    CARD
                } else {
                    Color32::TRANSPARENT
                };
                if fill != Color32::TRANSPARENT {
                    painter.rect_filled(rect, CornerRadius::same(8), fill);
                }
                if active {
                    painter.rect_stroke(
                        rect,
                        CornerRadius::same(8),
                        Stroke::new(1.0_f32, Color32::from_rgb(0x3D, 0x4C, 0x69)),
                        StrokeKind::Inside,
                    );
                }
                let color = if active {
                    TEXT
                } else if hovered {
                    TEXT_SOFT
                } else {
                    MUTED
                };
                painter.text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    *option,
                    semibold(12.5),
                    color,
                );
                if response.clicked() && !active {
                    *selected = index;
                    changed = true;
                }
                if hovered {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                }
            }
        });
    });
    if changed && *selected == selected_before {
        changed = false;
    }
    changed
}

// ---------------------------------------------------------------------------
// Toggle switch
// ---------------------------------------------------------------------------

/// A compact animated-looking switch. Returns true when toggled.
pub fn toggle(ui: &mut Ui, on: &mut bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(42.0, 24.0), Sense::click());
    let hovered = response.hovered();
    let painter = ui.painter();
    let radius = 12.0;
    let track = if *on {
        if hovered { ACCENT_HOVER } else { ACCENT }
    } else if hovered {
        Color32::from_rgb(0x33, 0x3F, 0x54)
    } else {
        Color32::from_rgb(0x27, 0x31, 0x42)
    };
    painter.rect_filled(rect, CornerRadius::same(12), track);
    if !*on {
        painter.rect_stroke(
            rect,
            CornerRadius::same(12),
            Stroke::new(1.0_f32, BORDER_LIGHT),
            StrokeKind::Inside,
        );
    }
    let knob_x = if *on {
        rect.right() - 12.0
    } else {
        rect.left() + 12.0
    };
    let knob = pos2(knob_x, rect.center().y);
    painter.circle_filled(
        knob,
        8.0,
        if *on {
            Color32::WHITE
        } else {
            Color32::from_rgb(0xB8, 0xC2, 0xD4)
        },
    );
    let _ = radius;
    let mut changed = false;
    if response.clicked() {
        *on = !*on;
        changed = true;
    }
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let _ = changed;
    changed
}

/// A settings row: title + description on the left, toggle on the right.
pub fn toggle_row(ui: &mut Ui, title: &str, description: &str, on: &mut bool) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 14.0;
        let toggle_space = 52.0;
        let text_width = (ui.available_width() - toggle_space).max(120.0);
        ui.allocate_ui_with_layout(vec2(text_width, 0.0), Layout::top_down(Align::LEFT), |ui| {
            ui.set_width(text_width);
            ui.add(Label::new(RichText::new(title).font(semibold(13.5)).color(TEXT)).wrap());
            ui.add_space(2.0);
            ui.add(Label::new(RichText::new(description).font(regular(12.0)).color(MUTED)).wrap());
        });
        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
            changed = toggle(ui, on);
        });
    });
    changed
}

// ---------------------------------------------------------------------------
// Cards and labels
// ---------------------------------------------------------------------------

/// A standard rounded card that fills the available width.
pub fn card<R>(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui) -> R) -> R {
    Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .corner_radius(16)
        .inner_margin(Margin::same(18))
        .show(ui, |ui| {
            let width = ui.available_width();
            ui.set_width(width);
            add_contents(ui)
        })
        .inner
}

/// Small uppercase label used above sections.
pub fn section_label(ui: &mut Ui, text: &str) {
    ui.label(
        RichText::new(text.to_uppercase())
            .font(semibold(10.5))
            .color(MUTED),
    );
}

/// Card heading: title on the left and optional widgets on the right.
pub fn card_header(ui: &mut Ui, title: &str, badge: Option<&str>, right: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).font(semibold(15.5)).color(TEXT));
        if let Some(badge) = badge {
            chip(ui, badge, CARD_ALT, MUTED);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            right(ui);
        });
    });
}

/// A pill label with a background.
pub fn chip(ui: &mut Ui, text: &str, bg: Color32, fg: Color32) -> Response {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), semibold(10.5), fg);
    let size = vec2(galley.size().x + 16.0, 21.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(7), bg);
    painter.galley(rect.center() - galley.size() * 0.5, galley, fg);
    response
}

/// A pill label with a coloured dot before the text.
pub fn dot_chip(ui: &mut Ui, text: &str, bg: Color32, fg: Color32, dot_color: Color32) -> Response {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), semibold(10.5), fg);
    let size = vec2(galley.size().x + 30.0, 21.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(7), bg);
    paint_dot(
        painter,
        pos2(rect.left() + 11.0, rect.center().y),
        3.0,
        dot_color,
    );
    painter.galley(
        pos2(rect.left() + 19.0, rect.center().y - galley.size().y * 0.5),
        galley,
        fg,
    );
    response
}

/// A field label with an optional `(count, max)` counter on the right.
pub fn field_header(ui: &mut Ui, label: &str, counter: Option<(usize, usize)>) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).font(semibold(12.5)).color(TEXT_SOFT));
        if let Some((count, max)) = counter {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let color = if count > max { DANGER } else { FAINT };
                ui.label(
                    RichText::new(format!("{count}/{max}"))
                        .font(medium(11.0))
                        .color(color),
                );
            });
        }
    });
}

/// A single-line text input using the GameVeil field style.
pub fn text_input(
    ui: &mut Ui,
    value: &mut String,
    hint: &str,
    char_limit: usize,
    id_salt: impl Hash,
) -> Response {
    text_input_ex(ui, value, hint, char_limit, id_salt, regular(14.0))
}

/// A single-line monospace input (client IDs, hashes, ...).
pub fn text_input_mono(
    ui: &mut Ui,
    value: &mut String,
    hint: &str,
    char_limit: usize,
    id_salt: impl Hash,
) -> Response {
    text_input_ex(ui, value, hint, char_limit, id_salt, mono(13.5))
}

fn text_input_ex(
    ui: &mut Ui,
    value: &mut String,
    hint: &str,
    char_limit: usize,
    id_salt: impl Hash,
    font: FontId,
) -> Response {
    ui.add(
        TextEdit::singleline(value)
            .id_salt(id_salt)
            .hint_text(RichText::new(hint).font(regular(13.5)).color(FAINT))
            .char_limit(char_limit)
            .font(font)
            .text_color(TEXT)
            .margin(Margin::symmetric(12, 10))
            .desired_width(f32::INFINITY),
    )
}

/// Small muted helper text below a field.
pub fn helper(ui: &mut Ui, text: &str) {
    ui.add(Label::new(RichText::new(text).font(regular(12.0)).color(MUTED)).wrap());
}

/// Helper text in the error colour.
pub fn error_text(ui: &mut Ui, text: &str) {
    ui.add(Label::new(RichText::new(text).font(regular(11.5)).color(DANGER)).wrap());
}

/// A thin divider line with custom spacing.
pub fn divider(ui: &mut Ui, top: f32, bottom: f32) {
    ui.add_space(top);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, 0, BORDER_SOFT);
    ui.add_space(bottom);
}

/// An inline warning banner. Returns true when the optional action is clicked.
pub fn warning_callout(ui: &mut Ui, text: &str, action_label: Option<&str>) -> bool {
    let (bg, border, dot_color) = (WARN_BG, Color32::from_rgb(0x56, 0x43, 0x1B), WARN);
    let mut action_clicked = false;
    Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, border))
        .corner_radius(12)
        .inner_margin(Margin::symmetric(12, 10))
        .show(ui, |ui| {
            let width = ui.available_width();
            ui.set_width(width);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                let action_space = if action_label.is_some() { 118.0 } else { 0.0 };
                let (dot_rect, _) = ui.allocate_exact_size(vec2(8.0, 20.0), Sense::hover());
                paint_dot(ui.painter(), dot_rect.center(), 3.5, dot_color);
                let text_width = (ui.available_width() - action_space).max(80.0);
                ui.allocate_ui_with_layout(
                    vec2(text_width, 0.0),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.set_width(text_width);
                        ui.add(
                            Label::new(RichText::new(text).font(regular(12.5)).color(TEXT_SOFT))
                                .wrap(),
                        );
                    },
                );
                if let Some(label) = action_label {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if button_small(ui, label, ButtonKind::Link, true).clicked() {
                            action_clicked = true;
                        }
                    });
                }
            });
        });
    action_clicked
}

// ---------------------------------------------------------------------------
// Tiles
// ---------------------------------------------------------------------------

/// Paint a rounded colour tile with a centered monogram.
pub fn paint_tile(
    painter: &Painter,
    rect: Rect,
    label: &str,
    color: Color32,
    radius: u8,
    font: FontId,
) {
    painter.rect_filled(rect, CornerRadius::same(radius), color);
    painter.rect_stroke(
        rect,
        CornerRadius::same(radius),
        Stroke::new(1.0_f32, Color32::from_white_alpha(22)),
        StrokeKind::Inside,
    );
    let galley = painter.layout_no_wrap(monogram(label), font, Color32::WHITE);
    painter.galley(rect.center() - galley.size() * 0.5, galley, Color32::WHITE);
}

/// Paint the GameVeil brand mark (green rounded square with a "G").
pub fn paint_logo(painter: &Painter, rect: Rect) {
    let radius = (rect.width() * 0.28).round().clamp(6.0, 18.0) as u8;
    painter.rect_filled(rect, CornerRadius::same(radius), ACCENT);
    // subtle darker bottom strip for depth
    let shade_rect = Rect::from_min_max(
        pos2(rect.left() + 2.0, rect.bottom() - rect.height() * 0.35),
        pos2(rect.right() - 2.0, rect.bottom() - 2.0),
    );
    painter.rect_filled(
        shade_rect,
        CornerRadius::same(radius.saturating_sub(2)),
        Color32::from_rgba_unmultiplied(0x04, 0x25, 0x14, 70),
    );
    let size = rect.height() * 0.62;
    let galley = painter.layout_no_wrap("G".to_owned(), bold(size), ACCENT_TEXT);
    painter.galley(rect.center() - galley.size() * 0.5, galley, ACCENT_TEXT);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monograms() {
        assert_eq!(monogram("Visual Studio Code"), "VS");
        assert_eq!(monogram("helldivers"), "H");
        assert_eq!(monogram("  "), "G");
        assert_eq!(monogram("7 Days to Die"), "7D");
    }

    #[test]
    fn seed_colors_are_deterministic() {
        assert_eq!(seed_color("abc"), seed_color("abc"));
        assert_ne!(seed_color("abc"), seed_color("abd"));
    }
}

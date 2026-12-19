//! The Discord-style activity card preview and the activity check panel.

use std::sync::Arc;

use chrono::{Local, TimeZone};
use eframe::egui::epaint::text::Galley;
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, Frame, Label, Layout, Margin, Painter, Response,
    RichText, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};

use super::theme::*;
use super::widgets;
use crate::profile::{
    ActivityKind, DEFAULT_CLIENT_ID, Profile, StatusDisplay, TimestampMode, unix_ms,
};
use crate::store::Settings;

/// Overline shown above the activity title, Discord style.
fn overline(kind: ActivityKind) -> &'static str {
    match kind {
        ActivityKind::Playing => "PLAYING A GAME",
        ActivityKind::Listening => "LISTENING TO",
        ActivityKind::Watching => "WATCHING",
        ActivityKind::Competing => "COMPETING IN",
    }
}

/// Title shown in the preview card.
pub fn preview_title<'a>(profile: &'a Profile, settings: &Settings) -> &'a str {
    if settings.send_name_override && !profile.name_override.trim().is_empty() {
        return profile.name_override.trim();
    }
    if !profile.label.trim().is_empty() {
        return profile.label.trim();
    }
    if !profile.details.trim().is_empty() {
        return profile.details.trim();
    }
    "Your activity"
}

/// Format a duration in seconds as `HH:MM:SS`.
pub fn format_clock(total_seconds: i64) -> String {
    let total = total_seconds.max(0);
    let hours = total / 3600;
    let minutes = (total % 3600) / 60;
    let seconds = total % 60;
    format!("{hours:02}:{minutes:02}:{seconds:02}")
}

/// Local wall-clock time such as `14:05`.
pub fn format_clock_time(ms: i64) -> String {
    match Local.timestamp_millis_opt(ms).single() {
        Some(dt) => dt.format("%H:%M").to_string(),
        None => "--:--".into(),
    }
}

/// Seconds elapsed for an elapsed-mode preview.
pub fn preview_elapsed_seconds(profile: &Profile, now_ms: i64) -> i64 {
    if profile.start_time <= 0 {
        return 0;
    }
    ((now_ms - profile.start_time) / 1000).max(0)
}

/// Seconds remaining for a countdown-mode preview (0 when expired).
pub fn preview_remaining_seconds(profile: &Profile, now_ms: i64) -> i64 {
    let end = profile
        .start_time
        .saturating_add(profile.countdown_duration_ms);
    ((end - now_ms) / 1000).max(0)
}

struct TextLine {
    galley: Arc<Galley>,
    gap_before: f32,
    color: Color32,
}

/// Paint the Discord-style activity card. Returns the allocated response.
pub fn paint_activity_card(ui: &mut Ui, profile: &Profile, settings: &Settings) -> Response {
    let width = ui.available_width().max(240.0);
    let pad = 18.0;
    let art_size = 90.0_f32;
    let gap = 14.0;
    let text_w = (width - 2.0 * pad - art_size - gap).max(96.0);
    let painter = ui.painter().clone();
    let now = unix_ms();

    let title = preview_title(profile, settings).to_owned();
    let details = profile.details.trim();
    let state = profile.state.trim();

    let mut lines: Vec<TextLine> = Vec::new();
    lines.push(TextLine {
        galley: painter.layout_no_wrap(
            overline(profile.activity_type).to_owned(),
            semibold(10.5),
            PREVIEW_MUTED,
        ),
        gap_before: 0.0,
        color: PREVIEW_MUTED,
    });
    lines.push(TextLine {
        galley: painter.layout(title.clone(), semibold(20.0), PREVIEW_TITLE, text_w),
        gap_before: 6.0,
        color: PREVIEW_TITLE,
    });

    let mut has_body = false;
    if !details.is_empty() {
        has_body = true;
        lines.push(TextLine {
            galley: painter.layout(details.to_owned(), regular(14.0), PREVIEW_TEXT, text_w),
            gap_before: 6.0,
            color: PREVIEW_TEXT,
        });
    }
    if !state.is_empty() {
        has_body = true;
        lines.push(TextLine {
            galley: painter.layout(state.to_owned(), regular(13.0), PREVIEW_MUTED, text_w),
            gap_before: 3.0,
            color: PREVIEW_MUTED,
        });
    }
    match profile.timestamp_mode {
        TimestampMode::Hidden => {}
        TimestampMode::Elapsed => {
            has_body = true;
            let text = format!(
                "Elapsed  {}",
                format_clock(preview_elapsed_seconds(profile, now))
            );
            lines.push(TextLine {
                galley: painter.layout(text, medium(12.5), PREVIEW_MUTED, text_w),
                gap_before: 8.0,
                color: PREVIEW_MUTED,
            });
        }
        TimestampMode::Countdown => {
            has_body = true;
            let text = format!(
                "Remaining  {}",
                format_clock(preview_remaining_seconds(profile, now))
            );
            lines.push(TextLine {
                galley: painter.layout(text, medium(12.5), PREVIEW_MUTED, text_w),
                gap_before: 8.0,
                color: PREVIEW_MUTED,
            });
        }
    }
    if let (Some(current), Some(max)) = (profile.party_current, profile.party_max) {
        has_body = true;
        let text = format!("{current} of {max} in party");
        lines.push(TextLine {
            galley: painter.layout(text, regular(12.5), PREVIEW_MUTED, text_w),
            gap_before: 3.0,
            color: PREVIEW_MUTED,
        });
    }
    if !has_body {
        lines.push(TextLine {
            galley: painter.layout(
                "Fill in details, state or a timer to see them here.".to_owned(),
                regular(12.5),
                FAINT,
                text_w,
            ),
            gap_before: 8.0,
            color: FAINT,
        });
    }

    let text_height: f32 = lines
        .iter()
        .map(|line| line.gap_before + line.galley.size().y)
        .sum();
    let top_height = text_height.max(art_size);

    let visible_buttons: Vec<&crate::profile::Button> = profile
        .buttons
        .iter()
        .filter(|b| !b.label.trim().is_empty() && !b.url.trim().is_empty())
        .take(2)
        .collect();
    let buttons_height = if visible_buttons.is_empty() {
        0.0
    } else {
        16.0 + visible_buttons.len() as f32 * 34.0 + (visible_buttons.len() as f32 - 1.0) * 8.0
    };
    let total_height = pad + top_height + buttons_height + pad;

    let (rect, response) = ui.allocate_exact_size(vec2(width, total_height), Sense::hover());

    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(18), PREVIEW_BG);
    painter.rect_stroke(
        rect,
        CornerRadius::same(18),
        Stroke::new(1.0_f32, PREVIEW_BORDER),
        StrokeKind::Inside,
    );

    // Left column: overline, title, details, state, timer, party.
    let mut y = rect.top() + pad;
    let x = rect.left() + pad;
    for line in &lines {
        y += line.gap_before;
        painter.galley(pos2(x, y), line.galley.clone(), line.color);
        y += line.galley.size().y;
    }

    // Right column: large artwork tile with optional small badge.
    let art_rect = egui::Rect::from_min_size(
        pos2(rect.right() - pad - art_size, rect.top() + pad),
        Vec2::splat(art_size),
    );
    paint_art(painter, art_rect, profile, &title);

    // Buttons under the card body.
    if !visible_buttons.is_empty() {
        let mut button_y = rect.top() + pad + top_height + 16.0;
        let button_width = width - 2.0 * pad;
        for (index, button) in visible_buttons.iter().enumerate() {
            let button_rect = egui::Rect::from_min_size(
                pos2(rect.left() + pad, button_y),
                vec2(button_width, 34.0),
            );
            painter.rect_filled(button_rect, CornerRadius::same(9), PREVIEW_BUTTON);
            painter.rect_stroke(
                button_rect,
                CornerRadius::same(9),
                Stroke::new(1.0_f32, PREVIEW_BUTTON_BORDER),
                StrokeKind::Inside,
            );
            let label = widgets::ellipsize(
                painter,
                button.label.trim(),
                medium(13.0),
                button_width - 28.0,
            );
            painter.text(
                button_rect.center(),
                Align2::CENTER_CENTER,
                label,
                medium(13.0),
                PREVIEW_TITLE,
            );
            button_y += 34.0
                + if index + 1 < visible_buttons.len() {
                    8.0
                } else {
                    0.0
                };
        }
    }

    response
}

/// Paint the large artwork placeholder/tile and the small overlay badge.
fn paint_art(painter: &Painter, art_rect: egui::Rect, profile: &Profile, title: &str) {
    let large = profile.large_image.trim();
    let small = profile.small_image.trim();

    if large.is_empty() {
        painter.rect_filled(
            art_rect,
            CornerRadius::same(16),
            Color32::from_rgb(0x1A, 0x22, 0x30),
        );
        painter.rect_stroke(
            art_rect,
            CornerRadius::same(16),
            Stroke::new(1.0_f32, Color32::from_rgb(0x2A, 0x34, 0x46)),
            StrokeKind::Inside,
        );
        let glyph = widgets::monogram(title);
        let galley =
            painter.layout_no_wrap(glyph, semibold(30.0), Color32::from_rgb(0x55, 0x63, 0x78));
        painter.galley(
            art_rect.center() - galley.size() * 0.5,
            galley,
            Color32::from_rgb(0x55, 0x63, 0x78),
        );
    } else {
        let color = widgets::seed_color(large);
        painter.rect_filled(art_rect, CornerRadius::same(16), color);
        // Two soft decorative blobs, kept fully inside the tile.
        let big_r = art_rect.width() * 0.27;
        painter.circle_filled(
            pos2(art_rect.left() + big_r + 4.0, art_rect.top() + big_r + 4.0),
            big_r,
            Color32::from_white_alpha(22),
        );
        painter.circle_filled(
            pos2(
                art_rect.right() - big_r - 3.0,
                art_rect.bottom() - big_r - 3.0,
            ),
            big_r,
            Color32::from_black_alpha(30),
        );
        painter.rect_stroke(
            art_rect,
            CornerRadius::same(16),
            Stroke::new(1.0_f32, Color32::from_white_alpha(28)),
            StrokeKind::Inside,
        );
        let galley =
            painter.layout_no_wrap(widgets::monogram(title), semibold(34.0), Color32::WHITE);
        painter.galley(
            art_rect.center() - galley.size() * 0.5,
            galley,
            Color32::WHITE,
        );
    }

    if !small.is_empty() {
        let radius = 17.0;
        let center = pos2(art_rect.right() - 4.0, art_rect.bottom() - 4.0);
        painter.circle_filled(center, radius + 3.0, PREVIEW_BG);
        painter.circle_filled(center, radius, widgets::seed_color(small));
        painter.circle_stroke(
            center,
            radius,
            Stroke::new(1.0_f32, Color32::from_white_alpha(40)),
        );
        let label = widgets::monogram(small);
        let galley = painter.layout_no_wrap(label, semibold(11.5), Color32::WHITE);
        painter.galley(center - galley.size() * 0.5, galley, Color32::WHITE);
    }
}

/// Warnings that are not hard validation errors but should be surfaced.
pub fn notices(profile: &Profile, settings: &Settings) -> Vec<String> {
    let mut notices = Vec::new();
    if profile.client_id.trim() == DEFAULT_CLIENT_ID {
        notices.push(
            "You're using the example Application ID. Replace it with your own app's ID so Discord shows your game."
                .to_owned(),
        );
    }
    let has_external = [&profile.large_image, &profile.small_image]
        .iter()
        .any(|value| crate::discord::images::is_http_url(value));
    if has_external && !settings.proxy_images {
        notices.push(
            "Image proxying is off. If an external image URL doesn't show up in Discord, turn proxying on in Settings."
                .to_owned(),
        );
    }
    notices
}

/// The "Activity check" panel below the preview card.
pub fn check_card(
    ui: &mut Ui,
    profile: &Profile,
    settings: &Settings,
    issues: &[String],
    notices: &[String],
) {
    Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .corner_radius(16)
        .inner_margin(Margin::same(16))
        .show(ui, |ui| {
            let width = ui.available_width();
            ui.set_width(width);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Activity check")
                        .font(semibold(14.0))
                        .color(TEXT),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if !issues.is_empty() {
                        widgets::dot_chip(ui, "Needs attention", WARN_BG, WARN, WARN);
                    } else if !notices.is_empty() {
                        widgets::dot_chip(ui, "Review", WARN_BG, WARN, WARN);
                    } else {
                        widgets::dot_chip(ui, "Ready", ACCENT_DIM, ACCENT, ACCENT);
                    }
                });
            });
            ui.add_space(4.0);

            let mut rows = 0usize;
            let max_rows = 4usize;
            for notice in notices.iter().take(max_rows) {
                bullet_row(ui, WARN, notice, TEXT_SOFT);
                rows += 1;
            }
            for issue in issues.iter().take(max_rows.saturating_sub(rows)) {
                bullet_row(ui, DANGER, issue, TEXT_SOFT);
                rows += 1;
            }
            let hidden = (notices.len() + issues.len()).saturating_sub(rows);
            if hidden > 0 {
                ui.label(
                    RichText::new(format!("+ {hidden} more…"))
                        .font(regular(12.0))
                        .color(MUTED),
                );
            }
            if issues.is_empty() && notices.is_empty() {
                bullet_row(
                    ui,
                    ACCENT,
                    "Everything looks good — this activity is ready for Discord.",
                    TEXT_SOFT,
                );
            }

            let has_external = [&profile.large_image, &profile.small_image]
                .iter()
                .any(|value| crate::discord::images::is_http_url(value));
            if has_external && settings.proxy_images {
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let (dot_rect, _) = ui.allocate_exact_size(vec2(8.0, 18.0), Sense::hover());
                    widgets::paint_dot(ui.painter(), dot_rect.center(), 3.0, INFO);
                    ui.add(
                        Label::new(
                            RichText::new(
                                "External images are uploaded through Discord when you go live.",
                            )
                            .font(regular(12.0))
                            .color(MUTED),
                        )
                        .wrap(),
                    );
                });
            }
        });
}

fn bullet_row(ui: &mut Ui, color: Color32, text: &str, text_color: Color32) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let (dot_rect, _) = ui.allocate_exact_size(vec2(8.0, 18.0), Sense::hover());
        widgets::paint_dot(ui.painter(), dot_rect.center(), 3.0, color);
        ui.add(Label::new(RichText::new(text).font(regular(12.5)).color(text_color)).wrap());
    });
}

/// Short hint about how stock Discord picks the title, shown under the check card.
pub fn footnote(ui: &mut Ui) {
    ui.add_space(2.0);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let (dot_rect, _) = ui.allocate_exact_size(vec2(6.0, 18.0), Sense::hover());
        widgets::paint_dot(ui.painter(), dot_rect.center(), 2.5, FAINT);
        ui.add(
            Label::new(
                RichText::new(
                    "Stock Discord decides the title, icon and art from your Application ID. The profile name above is how GameVeil and the preview refer to this activity.",
                )
                .font(regular(11.5))
                .color(FAINT),
            )
            .wrap(),
        );
    });
}

/// Status display description (used by the editor's fine-tuning section).
pub fn status_display_hint(mode: StatusDisplay) -> &'static str {
    match mode {
        StatusDisplay::Name => "Members see: Playing [your application's name].",
        StatusDisplay::State => "Members see: Playing [the state line].",
        StatusDisplay::Details => "Members see: Playing [the details line].",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::Button;

    #[test]
    fn clock_formatting() {
        assert_eq!(format_clock(0), "00:00:00");
        assert_eq!(format_clock(61), "00:01:01");
        assert_eq!(format_clock(3661), "01:01:01");
        assert_eq!(format_clock(360_000), "100:00:00");
        assert_eq!(format_clock(-5), "00:00:00");
    }

    #[test]
    fn timer_helpers() {
        let mut p = Profile::new("x");
        p.start_time = 1_000_000;
        p.countdown_duration_ms = 60_000;
        assert_eq!(preview_elapsed_seconds(&p, 1_125_000), 125);
        assert_eq!(preview_elapsed_seconds(&p, 900_000), 0);
        assert_eq!(preview_remaining_seconds(&p, 1_030_000), 30);
        assert_eq!(preview_remaining_seconds(&p, 2_000_000), 0);
    }

    #[test]
    fn preview_title_rules() {
        let mut settings = Settings::default();
        let mut p = Profile::new("My Game");
        p.name_override = "Vencord Name".into();
        assert_eq!(preview_title(&p, &settings), "My Game");
        settings.send_name_override = true;
        assert_eq!(preview_title(&p, &settings), "Vencord Name");
        p.name_override.clear();
        assert_eq!(preview_title(&p, &settings), "My Game");
        p.label.clear();
        p.details = "Details title".into();
        assert_eq!(preview_title(&p, &settings), "Details title");
    }

    #[test]
    fn notices_cover_placeholder_and_proxy() {
        let mut settings = Settings::default();
        let mut p = Profile::new("x");
        p.client_id = DEFAULT_CLIENT_ID.into();
        p.large_image = "https://example.com/a.png".into();
        assert_eq!(notices(&p, &settings).len(), 1);
        settings.proxy_images = false;
        assert_eq!(notices(&p, &settings).len(), 2);
        p.buttons.push(Button::default());
        // no additional notice for buttons
        assert_eq!(notices(&p, &settings).len(), 2);
    }
}

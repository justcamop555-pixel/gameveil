//! Left sidebar: brand, profile list, new/template actions and connection
//! status.

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, CursorIcon, Frame, Label, Layout, Margin, RichText,
    Sense, Stroke, StrokeKind, Ui, pos2, vec2,
};

use super::theme::*;
use super::widgets::{self, ButtonKind};
use super::{Action, ConnectionState};
use crate::profile::Profile;

const LIST_BOTTOM_RESERVE: f32 = 206.0;

/// Render the sidebar content.
pub fn show(
    ui: &mut Ui,
    profiles: &[Profile],
    selected_id: Option<&str>,
    live_id: Option<&str>,
    connection: &ConnectionState,
    actions: &mut Vec<Action>,
) {
    // Manage vertical spacing explicitly below so the profile list and the
    // bottom controls always fit inside the panel.
    ui.spacing_mut().item_spacing.y = 0.0;
    brand(ui);
    ui.add_space(18.0);

    // Profiles heading.
    ui.horizontal(|ui| {
        widgets::section_label(ui, "Profiles");
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new(format!("{}", profiles.len()))
                    .font(medium(11.0))
                    .color(FAINT),
            );
        });
    });
    ui.add_space(4.0);

    let available = ui.available_height();
    let list_height = (available - LIST_BOTTOM_RESERVE).max(120.0);
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), list_height),
        Layout::top_down(Align::Min),
        |ui| {
            egui::ScrollArea::vertical()
                .id_salt("profiles_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    if profiles.is_empty() {
                        ui.add(
                            Label::new(
                                RichText::new("No profiles yet. Create one to get started.")
                                    .font(regular(12.5))
                                    .color(MUTED),
                            )
                            .wrap(),
                        );
                    }
                    for profile in profiles {
                        let live = live_id.is_some_and(|id| id == profile.id);
                        let is_current = selected_id.is_some_and(|id| id == profile.id);
                        if profile_row(ui, profile, is_current, live) {
                            actions.push(Action::SelectProfile(profile.id.clone()));
                        }
                    }
                });
        },
    );

    // New / templates.
    ui.add_space(8.0);
    let row_width = ui.available_width();
    let gap = 8.0;
    let button_width = ((row_width - gap) / 2.0).max(70.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        if widgets::button_ex(
            ui,
            "+  New",
            ButtonKind::Dark,
            true,
            Some(button_width),
            34.0,
            semibold(12.5),
            10.0,
        )
        .on_hover_text("Create an empty activity profile")
        .clicked()
        {
            actions.push(Action::NewProfile);
        }
        if widgets::button_ex(
            ui,
            "Templates",
            ButtonKind::Dark,
            true,
            Some(button_width),
            34.0,
            semibold(12.5),
            10.0,
        )
        .on_hover_text("Start from a ready-made example")
        .clicked()
        {
            actions.push(Action::OpenTemplates);
        }
    });

    ui.add_space(10.0);
    connection_card(ui, connection);
    ui.add_space(8.0);

    let width = ui.available_width();
    if widgets::button_ex(
        ui,
        "Settings",
        ButtonKind::Secondary,
        true,
        Some(width),
        34.0,
        semibold(12.5),
        10.0,
    )
    .clicked()
    {
        actions.push(Action::OpenSettings);
    }

    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Open source · MIT")
                .font(regular(10.5))
                .color(FAINT),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new(concat!("v", env!("CARGO_PKG_VERSION")))
                    .font(regular(10.5))
                    .color(FAINT),
            );
        });
    });
}

fn brand(ui: &mut Ui) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 11.0;
        let (logo_rect, _) = ui.allocate_exact_size(vec2(38.0, 38.0), Sense::hover());
        widgets::paint_logo(ui.painter(), logo_rect);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.add_space(1.0);
            ui.label(RichText::new("GameVeil").font(semibold(20.0)).color(TEXT));
            ui.label(
                RichText::new("Discord presence studio")
                    .font(regular(11.0))
                    .color(MUTED),
            );
        });
    });
}

/// Draw one profile row. Returns true when clicked.
fn profile_row(ui: &mut Ui, profile: &Profile, is_current: bool, live: bool) -> bool {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, 54.0), Sense::click());
    let hovered = response.hovered();
    let painter = ui.painter();

    let (fill, stroke) = if is_current {
        (
            Color32::from_rgb(0x14, 0x26, 0x1E),
            Color32::from_rgb(0x27, 0x55, 0x3C),
        )
    } else if hovered {
        (CARD, BORDER_SOFT)
    } else {
        (Color32::TRANSPARENT, Color32::TRANSPARENT)
    };
    if fill != Color32::TRANSPARENT {
        painter.rect_filled(rect, CornerRadius::same(12), fill);
    }
    if stroke != Color32::TRANSPARENT {
        painter.rect_stroke(
            rect,
            CornerRadius::same(12),
            Stroke::new(1.0_f32, stroke),
            StrokeKind::Inside,
        );
    }
    if is_current {
        let bar = egui::Rect::from_min_size(
            pos2(rect.left() + 2.0, rect.center().y - 11.0),
            vec2(3.0, 22.0),
        );
        painter.rect_filled(bar, CornerRadius::same(2), ACCENT);
    }

    let tile_rect = egui::Rect::from_min_size(
        pos2(rect.left() + 12.0, rect.center().y - 16.0),
        vec2(32.0, 32.0),
    );
    widgets::paint_tile(
        painter,
        tile_rect,
        &profile.label,
        widgets::seed_color(&profile.label),
        9,
        semibold(13.0),
    );

    let text_x = tile_rect.right() + 10.0;
    let text_width = (rect.right() - text_x - 18.0).max(40.0);
    let title = if profile.label.trim().is_empty() {
        "Untitled activity"
    } else {
        profile.label.trim()
    };
    widgets::paint_ellipsized(
        painter,
        pos2(text_x, rect.center().y - 9.0),
        Align2::LEFT_CENTER,
        title,
        semibold(13.0),
        if is_current { TEXT } else { TEXT_SOFT },
        text_width,
    );

    let detail = profile.details.trim();
    let secondary = profile.state.trim();
    let snippet = if !detail.is_empty() {
        detail
    } else if !secondary.is_empty() {
        secondary
    } else {
        "No details yet"
    };
    let subtitle = format!("{} · {}", profile.activity_type.label(), snippet);
    widgets::paint_ellipsized(
        painter,
        pos2(text_x, rect.center().y + 9.0),
        Align2::LEFT_CENTER,
        &subtitle,
        regular(11.5),
        if snippet == "No details yet" {
            FAINT
        } else {
            MUTED
        },
        text_width,
    );

    if live {
        widgets::paint_dot(
            painter,
            pos2(rect.right() - 14.0, rect.center().y),
            3.5,
            ACCENT,
        );
    }

    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    response.clicked()
}

fn connection_card(ui: &mut Ui, connection: &ConnectionState) {
    let (color, title, detail, tooltip): (Color32, String, String, Option<String>) =
        match connection {
            ConnectionState::Disconnected => (
                FAINT,
                "Not connected".into(),
                "Go live to connect to Discord".into(),
                None,
            ),
            ConnectionState::Connecting => (
                WARN,
                "Connecting…".into(),
                "Looking for the Discord desktop app".into(),
                None,
            ),
            ConnectionState::Connected {
                username, endpoint, ..
            } => (
                ACCENT,
                "Connected to Discord".into(),
                match username {
                    Some(name) if !name.is_empty() => format!("@{name} · {endpoint}"),
                    _ => endpoint.clone(),
                },
                None,
            ),
            ConnectionState::Error { message, retrying } => {
                if *retrying {
                    (
                        WARN,
                        "Discord unavailable".into(),
                        "Retrying automatically…".into(),
                        Some(message.clone()),
                    )
                } else {
                    (
                        DANGER,
                        "Not connected".into(),
                        "See details".into(),
                        Some(message.clone()),
                    )
                }
            }
        };

    Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .corner_radius(12)
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            let width = ui.available_width();
            ui.set_width(width);
            let (rect, response) = ui.allocate_exact_size(vec2(width, 40.0), Sense::hover());
            let painter = ui.painter();
            let dot_y = rect.top() + 11.0;
            if matches!(connection, ConnectionState::Connecting) {
                painter.circle_filled(
                    pos2(rect.left() + 4.0, dot_y),
                    7.0,
                    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 26),
                );
            }
            widgets::paint_dot(painter, pos2(rect.left() + 4.0, dot_y), 4.0, color);
            let text_x = rect.left() + 18.0;
            let text_width = (rect.width() - 20.0).max(40.0);
            widgets::paint_ellipsized(
                painter,
                pos2(text_x, rect.top() + 2.0),
                Align2::LEFT_TOP,
                &title,
                semibold(12.5),
                TEXT,
                text_width,
            );
            widgets::paint_ellipsized(
                painter,
                pos2(text_x, rect.top() + 21.0),
                Align2::LEFT_TOP,
                &detail,
                regular(11.5),
                MUTED,
                text_width,
            );
            if let Some(tip) = tooltip {
                response.on_hover_text(tip);
            }
        });
}

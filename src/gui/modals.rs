//! Modal dialogs: settings, template picker, delete confirmation, unsaved
//! changes and the Application ID helper.

use std::path::Path;

use eframe::egui::{
    self, Align, Align2, Color32, Context, Frame, Id, Label, Layout, Margin, RichText, ScrollArea,
    Sense, Stroke, Ui, vec2,
};

use super::theme::*;
use super::widgets::{self, ButtonKind};
use super::{Action, PendingNav};
use crate::profile::{DEFAULT_CLIENT_ID, Profile, is_valid_client_id};
use crate::store::Settings;

const PORTAL_URL: &str = "https://discord.com/developers/applications";
const REPO_URL: &str = "https://github.com/gameveil/gameveil";

fn modal_frame() -> Frame {
    Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .corner_radius(18)
        .inner_margin(Margin::same(24))
        .shadow(egui::Shadow {
            offset: [0, 16],
            blur: 48,
            spread: 0,
            color: Color32::from_black_alpha(150),
        })
}

fn header(ui: &mut Ui, title: &str, subtitle: Option<&str>) {
    ui.label(RichText::new(title).font(semibold(20.0)).color(TEXT));
    if let Some(subtitle) = subtitle {
        ui.add_space(4.0);
        ui.add(Label::new(RichText::new(subtitle).font(regular(13.0)).color(MUTED)).wrap());
    }
    ui.add_space(14.0);
}

fn footer(ui: &mut Ui) {
    ui.add_space(16.0);
    widgets::divider(ui, 0.0, 14.0);
}

/// Settings dialog. Returns true when any setting changed.
pub fn settings(
    ctx: &Context,
    settings: &mut Settings,
    data_dir: &Path,
    actions: &mut Vec<Action>,
) -> bool {
    let before = settings.clone();
    egui::Modal::new(Id::new("gv_settings_modal"))
        .frame(modal_frame())
        .backdrop_color(Color32::from_black_alpha(150))
        .show(ctx, |ui| {
            ui.set_width(500.0);
            header(
                ui,
                "Settings",
                Some("Tune how GameVeil talks to Discord. Changes are saved automatically."),
            );

            widgets::section_label(ui, "Connection");
            widgets::toggle_row(
                ui,
                "Reconnect automatically",
                "If Discord closes or restarts, keep trying to reconnect and restore your activity.",
                &mut settings.auto_reconnect,
            );
            ui.add_space(8.0);
            widgets::toggle_row(
                ui,
                "Resume last activity on launch",
                "Start showing the last selected activity as soon as GameVeil opens.",
                &mut settings.auto_resume,
            );

            widgets::divider(ui, 14.0, 14.0);
            widgets::section_label(ui, "Images & compatibility");
            widgets::toggle_row(
                ui,
                "Proxy external images",
                "Download https:// image URLs and upload them through Discord's media proxy when you go live. Turn this off to send URLs as-is.",
                &mut settings.proxy_images,
            );
            ui.add_space(8.0);
            widgets::toggle_row(
                ui,
                "Send activity name override",
                "Only Vencord and Equicord display a custom activity name. Leave this off for stock Discord, which shows your application's name.",
                &mut settings.send_name_override,
            );

            widgets::divider(ui, 14.0, 14.0);
            widgets::section_label(ui, "Data");
            ui.add_space(4.0);
            Frame::new()
                .fill(FIELD)
                .stroke(Stroke::new(1.0_f32, BORDER_SOFT))
                .corner_radius(10)
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    let width = ui.available_width();
                    ui.set_width(width);
                    ui.add(
                        Label::new(
                            RichText::new(data_dir.display().to_string())
                                .font(mono(11.5))
                                .color(MUTED),
                        )
                        .wrap(),
                    );
                });
            ui.add_space(8.0);
            if widgets::button_small(ui, "Open data folder", ButtonKind::Dark, true).clicked() {
                actions.push(Action::OpenDataDir);
            }

            widgets::divider(ui, 14.0, 12.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(concat!("GameVeil v", env!("CARGO_PKG_VERSION"), " · MIT License"))
                        .font(regular(12.0))
                        .color(MUTED),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if widgets::button_ex(
                        ui,
                        "Source code ↗",
                        ButtonKind::Link,
                        true,
                        None,
                        24.0,
                        medium(12.0),
                        4.0,
                    )
                    .clicked()
                    {
                        actions.push(Action::OpenRepo);
                    }
                });
            });

            footer(ui);
            let width = ui.available_width();
            if widgets::button_ex(
                ui,
                "Done",
                ButtonKind::Primary,
                true,
                Some(width),
                40.0,
                semibold(14.0),
                16.0,
            )
            .clicked()
            {
                actions.push(Action::CloseModal);
            }
        });
    *settings != before
}

/// Template picker dialog.
pub fn templates(ctx: &Context, templates: &[Profile], actions: &mut Vec<Action>) {
    egui::Modal::new(Id::new("gv_templates_modal"))
        .frame(modal_frame())
        .backdrop_color(Color32::from_black_alpha(150))
        .show(ctx, |ui| {
            ui.set_width(560.0);
            header(
                ui,
                "Start from a template",
                Some("Templates are added as new editable profiles. Swap in your own Application ID before going live."),
            );

            ScrollArea::vertical()
                .id_salt("templates_scroll")
                .max_height(400.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 8.0;
                    for (index, template) in templates.iter().enumerate() {
                        template_row(ui, index, template, actions);
                    }
                });

            footer(ui);
            ui.horizontal(|ui| {
                if widgets::button(ui, "+  Start blank", ButtonKind::Dark, true).clicked() {
                    actions.push(Action::NewProfile);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if widgets::button(ui, "Cancel", ButtonKind::Ghost, true).clicked() {
                        actions.push(Action::CloseModal);
                    }
                });
            });
        });
}

fn template_row(ui: &mut Ui, index: usize, template: &Profile, actions: &mut Vec<Action>) {
    Frame::new()
        .fill(FIELD)
        .stroke(Stroke::new(1.0_f32, BORDER_SOFT))
        .corner_radius(12)
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            let width = ui.available_width();
            ui.set_width(width);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                let (tile_rect, _) = ui.allocate_exact_size(vec2(38.0, 38.0), Sense::hover());
                widgets::paint_tile(
                    ui.painter(),
                    tile_rect,
                    &template.label,
                    widgets::seed_color(&template.label),
                    10,
                    semibold(14.0),
                );
                let button_width = 72.0;
                let text_width = (ui.available_width() - button_width - 8.0).max(120.0);
                ui.allocate_ui_with_layout(
                    vec2(text_width, 0.0),
                    Layout::top_down(Align::LEFT),
                    |ui| {
                        ui.set_width(text_width);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            ui.label(
                                RichText::new(&template.label)
                                    .font(semibold(13.5))
                                    .color(TEXT),
                            );
                            widgets::chip(ui, template.activity_type.label(), CARD_ALT, MUTED);
                        });
                        let detail = if !template.details.trim().is_empty() {
                            template.details.trim()
                        } else {
                            "No details"
                        };
                        let state = if !template.state.trim().is_empty() {
                            format!(" · {}", template.state.trim())
                        } else {
                            String::new()
                        };
                        ui.add(
                            Label::new(
                                RichText::new(format!("{detail}{state}"))
                                    .font(regular(12.0))
                                    .color(MUTED),
                            )
                            .truncate(),
                        );
                    },
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if widgets::button_ex(
                        ui,
                        "Use",
                        ButtonKind::Secondary,
                        true,
                        Some(button_width),
                        32.0,
                        semibold(12.5),
                        10.0,
                    )
                    .clicked()
                    {
                        actions.push(Action::ApplyTemplate(index));
                    }
                });
            });
        });
}

/// Confirmation for deleting a profile.
pub fn confirm_delete(ctx: &Context, label: &str, live: bool, actions: &mut Vec<Action>) {
    egui::Modal::new(Id::new("gv_delete_modal"))
        .frame(modal_frame())
        .backdrop_color(Color32::from_black_alpha(150))
        .show(ctx, |ui| {
            ui.set_width(390.0);
            header(ui, "Delete profile?", None);
            ui.add(
                Label::new(
                    RichText::new(format!(
                        "“{label}” will be permanently removed from this computer. This can't be undone."
                    ))
                    .font(regular(13.5))
                    .color(TEXT_SOFT),
                )
                .wrap(),
            );
            if live {
                ui.add_space(8.0);
                widgets::warning_callout(
                    ui,
                    "This profile is currently live on Discord. Deleting it will also stop sharing it.",
                    None,
                );
            }
            footer(ui);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::button(ui, "Delete profile", ButtonKind::Danger, true).clicked() {
                    actions.push(Action::ConfirmDelete);
                }
                if widgets::button(ui, "Cancel", ButtonKind::Ghost, true).clicked() {
                    actions.push(Action::CloseModal);
                }
            });
        });
}

/// Prompt shown when leaving a profile with unsaved edits.
pub fn unsaved(ctx: &Context, label: &str, pending: &PendingNav, actions: &mut Vec<Action>) {
    egui::Modal::new(Id::new("gv_unsaved_modal"))
        .frame(modal_frame())
        .backdrop_color(Color32::from_black_alpha(150))
        .show(ctx, |ui| {
            ui.set_width(420.0);
            header(ui, "Unsaved changes", None);
            let action_text = match pending {
                PendingNav::Quit => "before quitting",
                PendingNav::Select(_) => "before switching profiles",
                PendingNav::New => "before creating a new profile",
                PendingNav::Template(_) => "before adding a template",
            };
            ui.add(
                Label::new(
                    RichText::new(format!("Save your changes to “{label}” {action_text}?"))
                        .font(regular(13.5))
                        .color(TEXT_SOFT),
                )
                .wrap(),
            );
            ui.add_space(4.0);
            widgets::helper(
                ui,
                "If you discard them, the edits since your last save will be lost.",
            );
            footer(ui);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let save_label = match pending {
                    PendingNav::Quit => "Save & quit",
                    _ => "Save",
                };
                if widgets::button(ui, save_label, ButtonKind::Primary, true).clicked() {
                    actions.push(Action::UnsavedSave);
                }
                if widgets::button(ui, "Discard", ButtonKind::DangerGhost, true).clicked() {
                    actions.push(Action::UnsavedDiscard);
                }
                if widgets::button(ui, "Cancel", ButtonKind::Ghost, true).clicked() {
                    actions.push(Action::CloseModal);
                }
            });
        });
}

/// Helper for entering a Discord Application ID, with instructions.
pub fn app_id_help(ctx: &Context, value: &mut String, actions: &mut Vec<Action>) {
    egui::Modal::new(Id::new("gv_appid_modal"))
        .frame(modal_frame())
        .backdrop_color(Color32::from_black_alpha(150))
        .show(ctx, |ui| {
            ui.set_width(490.0);
            header(
                ui,
                "Use your own Discord application",
                Some("Discord shows the name, icon and art assets of the application behind your activity. It takes about a minute to create one — no bot token or login is needed."),
            );

            step(ui, 1, "Open the Discord Developer Portal and create a New Application. Name it whatever you want Discord to display as the game.");
            step(ui, 2, "Optional: upload Rich Presence art assets on the app's Rich Presence page, or simply use public image URLs in GameVeil.");
            step(ui, 3, "Copy the Application ID from the app's General Information page and paste it below.");
            ui.add_space(12.0);

            widgets::field_header(ui, "Application ID", None);
            let valid = is_valid_client_id(value) && value.trim() != DEFAULT_CLIENT_ID;
            let response = widgets::text_input_mono(
                ui,
                value,
                "e.g. 123456789012345678",
                20,
                "appid_modal_input",
            );
            if value.is_empty() {
                response.request_focus();
            }
            ui.add_space(2.0);
            if value.trim().is_empty() {
                helpers_status(ui, FAINT, "Paste the 17–20 digit ID from the Developer Portal.");
            } else if valid {
                helpers_status(ui, ACCENT, "Looks like a valid Application ID.");
            } else {
                helpers_status(
                    ui,
                    DANGER,
                    "That doesn't look like an Application ID yet. It should be 17–20 digits.",
                );
            }

            footer(ui);
            ui.horizontal(|ui| {
                if widgets::button_ex(
                    ui,
                    "Developer Portal ↗",
                    ButtonKind::Link,
                    true,
                    None,
                    38.0,
                    medium(12.5),
                    4.0,
                )
                .clicked()
                {
                    actions.push(Action::OpenPortal);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if widgets::button(ui, "Use this ID", ButtonKind::Primary, valid).clicked() {
                        actions.push(Action::SubmitAppId);
                    }
                    if widgets::button(ui, "Cancel", ButtonKind::Ghost, true).clicked() {
                        actions.push(Action::CloseModal);
                    }
                });
            });
        });
}

fn step(ui: &mut Ui, number: u32, text: &str) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let (rect, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
        let painter = ui.painter();
        painter.circle_filled(rect.center(), 11.0, ACCENT_DIM);
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            number.to_string(),
            semibold(11.5),
            ACCENT,
        );
        let text_width = (ui.available_width() - 4.0).max(100.0);
        ui.allocate_ui_with_layout(vec2(text_width, 0.0), Layout::top_down(Align::LEFT), |ui| {
            ui.set_width(text_width);
            ui.add(Label::new(RichText::new(text).font(regular(13.0)).color(TEXT_SOFT)).wrap());
        });
    });
    ui.add_space(6.0);
}

fn helpers_status(ui: &mut Ui, color: Color32, text: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 7.0;
        let (dot_rect, _) = ui.allocate_exact_size(vec2(8.0, 18.0), Sense::hover());
        widgets::paint_dot(ui.painter(), dot_rect.center(), 3.0, color);
        ui.add(Label::new(RichText::new(text).font(regular(12.0)).color(color)).wrap());
    });
}

/// The URL opened by Action::OpenPortal.
pub const fn portal_url() -> &'static str {
    PORTAL_URL
}

/// The URL opened by Action::OpenRepo.
pub const fn repo_url() -> &'static str {
    REPO_URL
}

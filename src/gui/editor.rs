//! The activity builder column: identity, activity text, timer, artwork,
//! party/buttons and display options.

use eframe::egui::{self, Align, Color32, DragValue, Layout, RichText, Ui};

use super::Action;
use super::preview::{format_clock_time, status_display_hint};
use super::theme::*;
use super::widgets::{self, ButtonKind};
use crate::profile::{
    ActivityKind, Button, DEFAULT_CLIENT_ID, MAX_ASSET_TEXT, MAX_BUTTON_LABEL, MAX_DETAILS,
    MAX_NAME, MAX_PARTY_ID, MAX_STATE, MAX_URL, Profile, StatusDisplay, TimestampMode, char_len,
    is_valid_client_id, unix_ms, validate_image, validate_url,
};

const MAX_COUNTDOWN_MINUTES: u64 = 7 * 24 * 60;
const MAX_ELAPSED_MINUTES: u64 = 365 * 24 * 60;

/// Render the whole editor column.
pub fn show(
    ui: &mut Ui,
    draft: &mut Profile,
    settings: &crate::store::Settings,
    focus_client_id: &mut bool,
    actions: &mut Vec<Action>,
) {
    identity_card(ui, draft, settings, focus_client_id, actions);
    ui.add_space(14.0);
    activity_card(ui, draft);
    ui.add_space(14.0);
    timer_card(ui, draft);
    ui.add_space(14.0);
    artwork_card(ui, draft, settings);
    ui.add_space(14.0);
    extras_card(ui, draft);
    ui.add_space(14.0);
    display_card(ui, draft);
    ui.add_space(8.0);
}

fn identity_card(
    ui: &mut Ui,
    draft: &mut Profile,
    settings: &crate::store::Settings,
    focus_client_id: &mut bool,
    actions: &mut Vec<Action>,
) {
    widgets::card(ui, |ui| {
        widgets::card_header(ui, "Discord application", Some("Required"), |_| {});
        widgets::helper(
            ui,
            "GameVeil shows an activity through a Discord application. Its name, icon and uploaded art assets are what friends see on your profile.",
        );
        ui.add_space(4.0);

        let client_id = draft.client_id.trim();
        let uses_example = client_id == DEFAULT_CLIENT_ID;
        if uses_example
            && widgets::warning_callout(
                ui,
                "You're using the example Application ID. Replace it with your own app's ID to show your game's name and art.",
                Some("Use my ID"),
            )
        {
            actions.push(Action::OpenAppIdHelp);
        }
        if uses_example {
            ui.add_space(4.0);
        }

        widgets::field_header(ui, "Application ID", None);
        let response = widgets::text_input_mono(
            ui,
            &mut draft.client_id,
            "17–20 digit ID from the Discord Developer Portal",
            20,
            "client_id",
        );
        if *focus_client_id {
            response.request_focus();
            *focus_client_id = false;
        }

        // Inline status + portal link on the same row.
        ui.horizontal(|ui| {
            let (color, status) = if draft.client_id.trim().is_empty() {
                (FAINT, "Paste your application's ID to continue.")
            } else if uses_example {
                (WARN, "Example ID — replace it with your own.")
            } else if is_valid_client_id(&draft.client_id) {
                (ACCENT, "Valid application ID.")
            } else {
                (DANGER, "Must be 17–20 digits, numbers only.")
            };
            let (dot_rect, _) = ui.allocate_exact_size(egui::vec2(8.0, 18.0), egui::Sense::hover());
            widgets::paint_dot(ui.painter(), dot_rect.center(), 3.0, color);
            ui.label(RichText::new(status).font(regular(12.0)).color(color));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::button_ex(
                    ui,
                    "Developer Portal ↗",
                    ButtonKind::Link,
                    true,
                    None,
                    24.0,
                    medium(12.0),
                    4.0,
                )
                .on_hover_text("Open the Discord Developer Portal in your browser")
                .clicked()
                {
                    actions.push(Action::OpenPortal);
                }
            });
        });

        ui.add_space(4.0);
        widgets::field_header(ui, "Profile name", Some((char_len(draft.label.trim()), 64)));
        widgets::text_input(
            ui,
            &mut draft.label,
            "e.g. Helldivers 2",
            64,
            "profile_label",
        );
        widgets::helper(
            ui,
            "Used in GameVeil and the preview. Stock Discord displays the name of the application above.",
        );

        if settings.send_name_override {
            ui.add_space(4.0);
            widgets::field_header(
                ui,
                "Activity name override",
                Some((char_len(draft.name_override.trim()), MAX_NAME)),
            );
            widgets::text_input(
                ui,
                &mut draft.name_override,
                "Shown as the activity's name",
                MAX_NAME,
                "name_override",
            );
            widgets::helper(
                ui,
                "Sent to Discord as the activity name. Only clients that support name overrides (Vencord, Equicord) display it.",
            );
        }
    });
}

fn activity_card(ui: &mut Ui, draft: &mut Profile) {
    widgets::card(ui, |ui| {
        widgets::card_header(ui, "Activity", None, |_| {});
        widgets::section_label(ui, "Activity type");
        let labels: Vec<&str> = ActivityKind::ALL.iter().map(|k| k.label()).collect();
        let mut selected = ActivityKind::ALL
            .iter()
            .position(|k| *k == draft.activity_type)
            .unwrap_or(0);
        if widgets::segmented(ui, &labels, &mut selected, true) {
            draft.activity_type = ActivityKind::ALL[selected];
        }
        ui.add_space(6.0);

        widgets::field_header(
            ui,
            "Details",
            Some((char_len(draft.details.trim()), MAX_DETAILS)),
        );
        widgets::text_input(
            ui,
            &mut draft.details,
            "What you're doing — e.g. Ranked · Ascent",
            MAX_DETAILS,
            "details",
        );
        ui.add_space(2.0);

        widgets::field_header(ui, "State", Some((char_len(draft.state.trim()), MAX_STATE)));
        widgets::text_input(
            ui,
            &mut draft.state,
            "Extra context — e.g. In a squad · 2 of 4",
            MAX_STATE,
            "state",
        );
    });
}

fn timer_card(ui: &mut Ui, draft: &mut Profile) {
    widgets::card(ui, |ui| {
        widgets::card_header(ui, "Timer", None, |_| {});
        let labels = ["No timer", "Elapsed", "Countdown"];
        let mut selected = TimestampMode::ALL
            .iter()
            .position(|m| *m == draft.timestamp_mode)
            .unwrap_or(1);
        if widgets::segmented(ui, &labels, &mut selected, true) {
            let mode = TimestampMode::ALL[selected];
            draft.timestamp_mode = mode;
            match mode {
                TimestampMode::Hidden => {}
                TimestampMode::Elapsed => {
                    if draft.start_time <= 0 || draft.start_time > unix_ms() {
                        draft.start_time = unix_ms();
                    }
                }
                TimestampMode::Countdown => {
                    draft.start_time = unix_ms();
                    if draft.countdown_duration_ms <= 0 {
                        draft.countdown_duration_ms = 30 * 60 * 1000;
                    }
                }
            }
        }
        ui.add_space(6.0);

        match draft.timestamp_mode {
            TimestampMode::Hidden => {
                widgets::helper(ui, "No timer will be shown on your activity card.");
            }
            TimestampMode::Elapsed => elapsed_controls(ui, draft),
            TimestampMode::Countdown => countdown_controls(ui, draft),
        }
    });
}

fn elapsed_controls(ui: &mut Ui, draft: &mut Profile) {
    let now = unix_ms();
    if draft.start_time <= 0 {
        draft.start_time = now;
    }
    let mut minutes_ago = ((now - draft.start_time).max(0) / 60_000) as u64;
    let mut set_minutes: Option<u64> = None;

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.label(
            RichText::new("Started")
                .font(regular(13.0))
                .color(TEXT_SOFT),
        );
        let response = ui.add(
            DragValue::new(&mut minutes_ago)
                .range(0..=MAX_ELAPSED_MINUTES)
                .speed(1.0)
                .suffix(" min ago")
                .update_while_editing(false),
        );
        if response.changed() {
            set_minutes = Some(minutes_ago);
        }
        ui.add_space(6.0);
        for (label, offset_minutes) in [("Now", 0u64), ("15m", 15), ("1h", 60), ("2h", 120)] {
            if widgets::button_small(ui, label, ButtonKind::Dark, true)
                .on_hover_text(format!("Start {} minutes ago", offset_minutes))
                .clicked()
            {
                set_minutes = Some(offset_minutes);
            }
        }
    });
    if let Some(minutes) = set_minutes {
        draft.start_time = unix_ms() - minutes as i64 * 60_000;
    }

    let start = draft.start_time;
    widgets::helper(
        ui,
        &format!(
            "Discord counts up from {}. The preview updates live; going live restarts the elapsed timer from this start time.",
            format_clock_time(start)
        ),
    );
}

fn countdown_controls(ui: &mut Ui, draft: &mut Profile) {
    let now = unix_ms();
    if draft.countdown_duration_ms <= 0 {
        draft.countdown_duration_ms = 30 * 60 * 1000;
    }
    let mut minutes = ((draft.countdown_duration_ms + 30_000) / 60_000)
        .clamp(1, MAX_COUNTDOWN_MINUTES as i64) as u64;
    let mut new_duration: Option<i64> = None;

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.label(
            RichText::new("Ends in")
                .font(regular(13.0))
                .color(TEXT_SOFT),
        );
        let response = ui.add(
            DragValue::new(&mut minutes)
                .range(1..=MAX_COUNTDOWN_MINUTES)
                .speed(1.0)
                .suffix(" min")
                .update_while_editing(false),
        );
        if response.changed() {
            new_duration = Some(minutes as i64 * 60_000);
        }
        ui.add_space(6.0);
        for (label, mins) in [
            ("15m", 15u64),
            ("30m", 30),
            ("1h", 60),
            ("2h", 120),
            ("4h", 240),
        ] {
            if widgets::button_small(ui, label, ButtonKind::Dark, true)
                .on_hover_text(format!("Set a {mins} minute countdown"))
                .clicked()
            {
                new_duration = Some(mins as i64 * 60_000);
            }
        }
    });
    if let Some(duration) = new_duration {
        draft.countdown_duration_ms = duration;
        // Restart the countdown from now so the full duration is shown.
        draft.start_time = unix_ms();
    }

    let end = draft.start_time.saturating_add(draft.countdown_duration_ms);
    let _ = now;
    let suffix = if draft.activity_type == ActivityKind::Listening
        || draft.activity_type == ActivityKind::Watching
    {
        " A progress bar is shown for Listening and Watching activities."
    } else {
        ""
    };
    widgets::helper(
        ui,
        &format!(
            "Discord counts down to {}. Going live restarts the countdown from the full duration if it has already run out.{suffix}",
            format_clock_time(end)
        ),
    );
}

fn artwork_card(ui: &mut Ui, draft: &mut Profile, settings: &crate::store::Settings) {
    widgets::card(ui, |ui| {
        widgets::card_header(ui, "Artwork", None, |_| {});
        widgets::helper(
            ui,
            if settings.proxy_images {
                "Use an uploaded Rich Presence asset key, or paste a public image URL. External URLs are fetched and uploaded through Discord automatically when you go live."
            } else {
                "Use an uploaded Rich Presence asset key, or paste a public image URL. Image proxying is off in Settings, so external URLs are sent to Discord as-is."
            },
        );
        ui.add_space(4.0);

        ui.columns(2, |cols| {
            // Large image row.
            widgets::field_header(&mut cols[0], "Large image", None);
            widgets::text_input(
                &mut cols[0],
                &mut draft.large_image,
                "URL or asset key",
                300,
                "large_image",
            );
            if let Err(err) = validate_image(&draft.large_image) {
                widgets::error_text(&mut cols[0], &err);
            }
            widgets::field_header(
                &mut cols[1],
                "Hover text",
                Some((char_len(draft.large_text.trim()), MAX_ASSET_TEXT)),
            );
            widgets::text_input(
                &mut cols[1],
                &mut draft.large_text,
                "Shown when hovering",
                MAX_ASSET_TEXT,
                "large_text",
            );
        });
        ui.add_space(6.0);
        widgets::divider(ui, 0.0, 10.0);
        ui.columns(2, |cols| {
            // Small image row.
            widgets::field_header(&mut cols[0], "Small image", None);
            widgets::text_input(
                &mut cols[0],
                &mut draft.small_image,
                "URL or asset key",
                300,
                "small_image",
            );
            if let Err(err) = validate_image(&draft.small_image) {
                widgets::error_text(&mut cols[0], &err);
            }
            widgets::field_header(
                &mut cols[1],
                "Hover text",
                Some((char_len(draft.small_text.trim()), MAX_ASSET_TEXT)),
            );
            widgets::text_input(
                &mut cols[1],
                &mut draft.small_text,
                "Shown when hovering",
                MAX_ASSET_TEXT,
                "small_text",
            );
        });
        ui.add_space(2.0);
        widgets::helper(
            ui,
            "The small image appears as a badge on the large image. Hover texts are tooltips shown in Discord.",
        );
    });
}

fn extras_card(ui: &mut Ui, draft: &mut Profile) {
    widgets::card(ui, |ui| {
        widgets::card_header(ui, "Party & buttons", None, |_| {});

        // --- Party -----------------------------------------------------
        let mut show_party = draft.party_current.is_some();
        ui.horizontal(|ui| {
            if widgets::toggle(ui, &mut show_party) {
                if show_party {
                    draft.party_current = Some(1);
                    draft.party_max = Some(4);
                } else {
                    draft.party_current = None;
                    draft.party_max = None;
                }
            }
            ui.label(
                RichText::new("Show a party size")
                    .font(medium(13.5))
                    .color(TEXT),
            );
        });
        if draft.party_current.is_some() || draft.party_max.is_some() {
            if draft.party_current.is_none() {
                draft.party_current = Some(1);
            }
            if draft.party_max.is_none() {
                draft.party_max = Some(4);
            }
            let max_allowed = draft.party_max.unwrap_or(4).clamp(2, 99);
            let mut current = draft.party_current.unwrap_or(1).clamp(1, max_allowed);
            let mut max = max_allowed;
            let mut changed = false;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.label(RichText::new("In party").font(regular(12.5)).color(MUTED));
                ui.push_id("party_current", |ui| {
                    let response = ui.add(
                        DragValue::new(&mut current)
                            .range(1..=max)
                            .speed(1.0)
                            .update_while_editing(false),
                    );
                    changed |= response.changed();
                });
                ui.label(RichText::new("of").font(regular(12.5)).color(MUTED));
                ui.push_id("party_max", |ui| {
                    let response = ui.add(
                        DragValue::new(&mut max)
                            .range(2..=99)
                            .speed(1.0)
                            .update_while_editing(false),
                    );
                    changed |= response.changed();
                });
                ui.label(RichText::new("players").font(regular(12.5)).color(MUTED));
            });
            if changed {
                max = max.max(2);
                current = current.clamp(1, max);
                draft.party_current = Some(current);
                draft.party_max = Some(max);
            }
            ui.add_space(2.0);
            widgets::field_header(
                ui,
                "Party ID (optional)",
                Some((char_len(draft.party_id.trim()), MAX_PARTY_ID)),
            );
            widgets::text_input(
                ui,
                &mut draft.party_id,
                "Leave blank for a new random ID each time you go live",
                MAX_PARTY_ID,
                "party_id",
            );
        } else {
            widgets::helper(
                ui,
                "Party size lets friends see how many players are in your group.",
            );
        }

        widgets::divider(ui, 12.0, 12.0);

        // --- Buttons ---------------------------------------------------
        let mut add_button = false;
        let mut remove_index: Option<usize> = None;
        ui.horizontal(|ui| {
            widgets::section_label(ui, "Buttons");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if draft.buttons.len() < 2
                    && widgets::button_small(ui, "+ Add button", ButtonKind::Dark, true).clicked()
                {
                    add_button = true;
                }
                widgets::chip(ui, &format!("{}/2", draft.buttons.len()), CARD_ALT, MUTED);
            });
        });

        if draft.buttons.is_empty() {
            widgets::helper(
                ui,
                "Add up to two link buttons that appear under your activity card in Discord.",
            );
        }

        let button_count = draft.buttons.len();
        for (index, button) in draft.buttons.iter_mut().enumerate() {
            egui::Frame::new()
                .fill(Color32::from_rgb(0x0F, 0x14, 0x1E))
                .stroke(egui::Stroke::new(1.0_f32, BORDER_SOFT))
                .corner_radius(12)
                .inner_margin(egui::Margin::same(12))
                .show(ui, |ui| {
                    let width = ui.available_width();
                    ui.set_width(width);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("Button {}", index + 1))
                                .font(semibold(12.5))
                                .color(TEXT_SOFT),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if widgets::remove_button(ui)
                                .on_hover_text("Remove this button")
                                .clicked()
                            {
                                remove_index = Some(index);
                            }
                        });
                    });
                    widgets::field_header(
                        ui,
                        "Label",
                        Some((char_len(button.label.trim()), MAX_BUTTON_LABEL)),
                    );
                    widgets::text_input(
                        ui,
                        &mut button.label,
                        "e.g. Watch trailer",
                        MAX_BUTTON_LABEL,
                        ("button_label", index),
                    );
                    ui.add_space(2.0);
                    widgets::field_header(ui, "URL", None);
                    let response = widgets::text_input(
                        ui,
                        &mut button.url,
                        "https://…",
                        MAX_URL,
                        ("button_url", index),
                    );
                    let _ = response;
                    if !button.url.trim().is_empty() {
                        if let Err(err) = validate_url(&button.url) {
                            widgets::error_text(ui, &err);
                        }
                    }
                });
            if index + 1 < button_count {
                ui.add_space(2.0);
            }
        }

        if let Some(index) = remove_index {
            draft.buttons.remove(index);
        }
        if add_button && draft.buttons.len() < 2 {
            draft.buttons.push(Button {
                label: String::new(),
                url: String::new(),
            });
        }
    });
}

fn display_card(ui: &mut Ui, draft: &mut Profile) {
    widgets::card(ui, |ui| {
        widgets::card_header(ui, "Discord display", None, |_| {});
        widgets::helper(
            ui,
            "Pick which line appears next to your name in Discord's member list. The profile popout always shows the full card.",
        );
        ui.add_space(2.0);
        widgets::section_label(ui, "Member list text");
        let labels = ["App name", "State line", "Details line"];
        let mut selected = StatusDisplay::ALL
            .iter()
            .position(|m| *m == draft.status_display)
            .unwrap_or(0);
        if widgets::segmented(ui, &labels, &mut selected, true) {
            draft.status_display = StatusDisplay::ALL[selected];
        }
        ui.add_space(2.0);
        widgets::helper(ui, status_display_hint(draft.status_display));
    });
}

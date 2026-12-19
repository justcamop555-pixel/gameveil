//! The data model for a game activity ("profile"), its validation rules and a
//! few helpers for presenting it.

use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::discord::activity::Activity;

/// Discord's longest-handled activity identifier. Applications created on the
/// Discord Developer Portal after mid-2024 use 19+ digits; some older IDs are
/// 17–18 digits, so we accept both.
pub const DEFAULT_CLIENT_ID: &str = "1300000000000000100";

/// Maximum lengths enforced by Discord for the activity fields.
pub const MAX_NAME: usize = 128;
pub const MAX_DETAILS: usize = 128;
pub const MAX_STATE: usize = 128;
pub const MAX_ASSET_TEXT: usize = 128;
pub const MAX_PARTY_ID: usize = 128;
pub const MAX_BUTTON_LABEL: usize = 32;
pub const MAX_URL: usize = 512;
pub const MAX_BUTTONS: usize = 2;
pub const MAX_PROFILES: usize = 100;

/// What kind of activity is shown: "Playing X", "Listening to X", ...
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ActivityKind {
    #[default]
    Playing,
    Listening,
    Watching,
    Competing,
}

impl ActivityKind {
    pub const ALL: [ActivityKind; 4] = [
        ActivityKind::Playing,
        ActivityKind::Listening,
        ActivityKind::Watching,
        ActivityKind::Competing,
    ];

    /// The integer Discord expects in the `type` field of an activity.
    pub const fn discord_type(self) -> u8 {
        match self {
            ActivityKind::Playing => 0,
            ActivityKind::Listening => 2,
            ActivityKind::Watching => 3,
            ActivityKind::Competing => 5,
        }
    }

    /// Short label used in the UI.
    pub const fn label(self) -> &'static str {
        match self {
            ActivityKind::Playing => "Playing",
            ActivityKind::Listening => "Listening to",
            ActivityKind::Watching => "Watching",
            ActivityKind::Competing => "Competing in",
        }
    }

    /// Label used in the member-list style sentence ("Listening to Spotify").
    pub const fn sentence_prefix(self) -> &'static str {
        match self {
            ActivityKind::Playing => "Playing",
            ActivityKind::Listening => "Listening to",
            ActivityKind::Watching => "Watching",
            ActivityKind::Competing => "Competing in",
        }
    }
}

impl fmt::Display for ActivityKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

/// Controls which field Discord shows next to the user's name in the member
/// list. Only takes effect when the application is configured with a name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum StatusDisplay {
    /// "Listening to Spotify"
    #[default]
    Name,
    /// "Listening to Rick Astley"
    State,
    /// "Listening to Never Gonna Give You Up"
    Details,
}

impl StatusDisplay {
    pub const ALL: [StatusDisplay; 3] = [
        StatusDisplay::Name,
        StatusDisplay::State,
        StatusDisplay::Details,
    ];

    pub const fn discord_value(self) -> u8 {
        match self {
            StatusDisplay::Name => 0,
            StatusDisplay::State => 1,
            StatusDisplay::Details => 2,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            StatusDisplay::Name => "Activity name",
            StatusDisplay::State => "State (second line)",
            StatusDisplay::Details => "Details (first line)",
        }
    }
}

/// How the timestamp fields should be produced.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TimestampMode {
    /// No timestamps are sent.
    Hidden,
    /// A start time, shown as "Elapsed: 01:23:45".
    #[default]
    Elapsed,
    /// A start time in the past and an end time, shown as "Remaining: 05:00".
    Countdown,
}

impl TimestampMode {
    pub const ALL: [TimestampMode; 3] = [
        TimestampMode::Hidden,
        TimestampMode::Elapsed,
        TimestampMode::Countdown,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            TimestampMode::Hidden => "No timer",
            TimestampMode::Elapsed => "Elapsed (start time)",
            TimestampMode::Countdown => "Countdown (start + end)",
        }
    }
}

/// A button shown under the activity. Discord allows at most two.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Button {
    pub label: String,
    pub url: String,
}

impl Default for Button {
    fn default() -> Self {
        Self {
            label: "Learn more".into(),
            url: "https://github.com/justcamop555-pixel/gameveil".into(),
        }
    }
}

/// Everything the user can customise for one fake game activity.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    /// Stable identifier, never sent to Discord.
    pub id: String,
    /// Name shown in the profile list.
    pub label: String,
    /// Discord application (client) ID whose name, icon and uploaded assets are used.
    pub client_id: String,

    pub activity_type: ActivityKind,
    /// Overrides the application name. Only honoured by clients that allow it
    /// (e.g. Vencord); stock Discord always shows the application name.
    pub name_override: String,
    pub details: String,
    pub state: String,
    pub status_display: StatusDisplay,

    pub timestamp_mode: TimestampMode,
    /// Unix time in milliseconds: start of the activity / reference point.
    pub start_time: i64,
    /// How far "now" sits between start and end for countdown mode (milliseconds).
    pub countdown_duration_ms: i64,

    pub large_image: String,
    pub large_text: String,
    pub small_image: String,
    pub small_text: String,

    /// `Some` when the party is shown at all.
    pub party_current: Option<u32>,
    pub party_max: Option<u32>,
    /// Party id. Empty means "generate one when the activity starts".
    pub party_id: String,

    pub buttons: Vec<Button>,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            id: String::new(),
            label: String::new(),
            client_id: String::new(),
            activity_type: ActivityKind::Playing,
            name_override: String::new(),
            details: String::new(),
            state: String::new(),
            status_display: StatusDisplay::Name,
            timestamp_mode: TimestampMode::Elapsed,
            start_time: 0,
            countdown_duration_ms: 60 * 60 * 1000,
            large_image: String::new(),
            large_text: String::new(),
            small_image: String::new(),
            small_text: String::new(),
            party_current: None,
            party_max: None,
            party_id: String::new(),
            buttons: Vec::new(),
        }
    }
}

/// Current unix time in milliseconds.
pub fn unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

/// Default start time for a freshly created profile: "now" rounded to the minute.
pub fn now_rounded_minute() -> i64 {
    let now = unix_ms();
    now - now.rem_euclid(60_000)
}

/// A stable, awkward-to-guess id such as `gv-3f9a2c71b4e8`.
pub fn generate_id() -> String {
    let mut bytes = [0u8; 6];
    getrandom::fill(&mut bytes).expect("system random number generator unavailable");
    let mut id = String::from("gv-");
    for b in bytes {
        id.push_str(&format!("{b:02x}"));
    }
    id
}

/// A random 32 character hex string, used as a Discord party id.
pub fn generate_party_id() -> String {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).expect("system random number generator unavailable");
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

impl Profile {
    /// A new profile with sensible defaults and a fresh id.
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            id: generate_id(),
            label: label.into(),
            client_id: DEFAULT_CLIENT_ID.into(),
            start_time: now_rounded_minute(),
            ..Self::default()
        }
    }

    /// Clamp all fields to Discord's limits. Used before saving and before
    /// building an activity so that an oversized field can never make Discord
    /// reject the whole presence.
    pub fn clamped(&self) -> Self {
        let mut p = self.clone();
        p.label = truncate_chars(p.label.trim(), 64).to_string();
        p.client_id = p.client_id.trim().to_string();
        p.name_override = truncate_chars(p.name_override.trim(), MAX_NAME).to_string();
        p.details = truncate_chars(p.details.trim(), MAX_DETAILS).to_string();
        p.state = truncate_chars(p.state.trim(), MAX_STATE).to_string();
        p.large_image = p.large_image.trim().to_string();
        p.large_text = truncate_chars(p.large_text.trim(), MAX_ASSET_TEXT).to_string();
        p.small_image = p.small_image.trim().to_string();
        p.small_text = truncate_chars(p.small_text.trim(), MAX_ASSET_TEXT).to_string();
        p.party_id = truncate_chars(p.party_id.trim(), MAX_PARTY_ID).to_string();
        if p.party_current.is_some() && p.party_max.is_none() {
            p.party_max = Some(8);
        }
        if p.party_max.is_some() && p.party_current.is_none() {
            p.party_current = Some(1);
        }
        if let Some(current) = &mut p.party_current {
            *current = (*current).min(i32::MAX as u32);
        }
        if let Some(max) = &mut p.party_max {
            *max = (*max).min(i32::MAX as u32);
        }
        p.buttons.truncate(MAX_BUTTONS);
        for button in &mut p.buttons {
            button.label = truncate_chars(button.label.trim(), MAX_BUTTON_LABEL).to_string();
            button.url = truncate_chars(button.url.trim(), MAX_URL).to_string();
        }
        p.buttons
            .retain(|b| !b.label.is_empty() && !b.url.is_empty());
        if p.countdown_duration_ms <= 0 {
            p.countdown_duration_ms = 60 * 60 * 1000;
        }
        p
    }

    /// Validate the profile, returning human readable problems.
    pub fn validate(&self) -> Vec<String> {
        let mut issues = Vec::new();

        if !is_valid_client_id(&self.client_id) {
            issues.push(format!(
                "Client ID must be the numeric application ID from the Discord Developer Portal (17–20 digits). Current value: {:?}",
                self.client_id
            ));
        }
        if self.label.trim().is_empty() {
            issues
                .push("Profile name is empty (the file will be named from the Client ID).".into());
        }
        if char_len(&self.details) > MAX_DETAILS {
            issues.push(format!(
                "Details is {} characters long; Discord allows at most {MAX_DETAILS}.",
                char_len(&self.details)
            ));
        }
        if char_len(&self.state) > MAX_STATE {
            issues.push(format!(
                "State is {} characters long; Discord allows at most {MAX_STATE}.",
                char_len(&self.state)
            ));
        }
        if char_len(&self.name_override) > MAX_NAME {
            issues.push(format!(
                "Activity name is {} characters long; Discord allows at most {MAX_NAME}.",
                char_len(&self.name_override)
            ));
        }
        if self.details.is_empty()
            && self.state.is_empty()
            && self.large_image.is_empty()
            && self.small_image.is_empty()
            && self.timestamp_mode == TimestampMode::Hidden
            && self.party_current.is_none()
        {
            issues.push(
                "This activity is empty: set at least details, state, an image or a timer.".into(),
            );
        }
        if char_len(&self.large_text) > MAX_ASSET_TEXT {
            issues.push(format!(
                "Large image text is {} characters long; Discord allows at most {MAX_ASSET_TEXT}.",
                char_len(&self.large_text)
            ));
        }
        if char_len(&self.small_text) > MAX_ASSET_TEXT {
            issues.push(format!(
                "Small image text is {} characters long; Discord allows at most {MAX_ASSET_TEXT}.",
                char_len(&self.small_text)
            ));
        }
        for (key, value) in [
            ("Large image", &self.large_image),
            ("Small image", &self.small_image),
        ] {
            if let Err(err) = validate_image(value) {
                issues.push(format!("{key}: {err}"));
            }
        }
        if let (Some(current), Some(max)) = (self.party_current, self.party_max) {
            if current > i32::MAX as u32 || max > i32::MAX as u32 {
                issues.push(format!("Party sizes must be at most {}.", i32::MAX));
            }
            if max == 0 || current > max {
                issues.push(format!(
                    "Party size {current} of {max} is impossible: the maximum must be at least 1 and not smaller than the current size."
                ));
            }
            if max == 1 {
                issues.push("A party with a maximum size of 1 is not shown by Discord.".into());
            }
        }
        if self.party_current.is_some() && self.party_max.is_none() {
            issues.push("Party size is missing a maximum.".into());
        }
        if char_len(&self.party_id) > MAX_PARTY_ID {
            issues.push(format!(
                "Party ID is {} characters long; Discord allows at most {MAX_PARTY_ID}.",
                char_len(&self.party_id)
            ));
        }
        if self.buttons.len() > MAX_BUTTONS {
            issues.push(format!(
                "{} buttons configured; Discord shows at most {MAX_BUTTONS}.",
                self.buttons.len()
            ));
        }
        for (i, button) in self.buttons.iter().enumerate() {
            let n = i + 1;
            if char_len(&button.label) > MAX_BUTTON_LABEL {
                issues.push(format!(
                    "Button {n} label is {} characters long; Discord allows at most {MAX_BUTTON_LABEL}.",
                    char_len(&button.label)
                ));
            }
            if button.label.trim().is_empty() {
                issues.push(format!("Button {n} has no label."));
            }
            if button.url.trim().is_empty() {
                issues.push(format!("Button {n} has no URL."));
            } else if let Err(err) = validate_url(&button.url) {
                issues.push(format!("Button {n} URL: {err}"));
            }
        }
        if self.timestamp_mode == TimestampMode::Countdown && self.countdown_duration_ms <= 0 {
            issues.push("Countdown duration must be positive.".into());
        }
        issues
    }

    /// The name Discord will show for the activity: the override if there is
    /// one, otherwise the profile label, otherwise a placeholder.
    pub fn display_name(&self) -> String {
        if !self.name_override.trim().is_empty() {
            return self.name_override.trim().to_string();
        }
        if !self.label.trim().is_empty() {
            return self.label.trim().to_string();
        }
        "Game".into()
    }

    /// Build the activity payload to send to Discord. `session_start` is the
    /// unix time (ms) the session started; it is used as the timestamp for
    /// elapsed/countdown modes when the configured start time is in the
    /// future or missing.
    ///
    /// `send_name_override` controls whether the optional `name` field is
    /// sent. Stock Discord ignores it (or rejects it on some versions), so
    /// callers should leave it off unless the user explicitly opted in for a
    /// client such as Vencord that supports name overrides.
    pub fn build_activity(&self, session_start: i64, send_name_override: bool) -> Activity {
        let p = self.clamped();
        let mut activity = Activity::new();

        if p.activity_type != ActivityKind::Playing {
            activity.activity_type = Some(p.activity_type.discord_type());
        }
        if p.status_display != StatusDisplay::Name {
            activity.status_display_type = Some(p.status_display.discord_value());
        }
        if send_name_override && !p.name_override.is_empty() {
            activity.name = Some(p.name_override.clone());
        }
        if !p.details.is_empty() {
            activity.details = Some(p.details.clone());
        }
        if !p.state.is_empty() {
            activity.state = Some(p.state.clone());
        }

        // Timestamps are evaluated against the real current time so that a
        // countdown that has run out is not re-started in the past.
        let now = unix_ms();
        match p.timestamp_mode {
            TimestampMode::Hidden => {}
            TimestampMode::Elapsed => {
                let start = if p.start_time > 0 && p.start_time <= now + 60_000 {
                    p.start_time
                } else {
                    session_start
                };
                activity.start_timestamp = Some(start);
            }
            TimestampMode::Countdown => {
                let end = p.start_time.saturating_add(p.countdown_duration_ms);
                let end = if end > now + 1000 {
                    end
                } else {
                    now.saturating_add(p.countdown_duration_ms)
                };
                activity.start_timestamp = Some(end.saturating_sub(p.countdown_duration_ms));
                activity.end_timestamp = Some(end);
            }
        }

        if !p.large_image.is_empty() || !p.large_text.is_empty() {
            activity.large_image = Some(p.large_image.clone()).filter(|s| !s.is_empty());
            activity.large_text = Some(p.large_text.clone()).filter(|s| !s.is_empty());
        }
        if !p.small_image.is_empty() || !p.small_text.is_empty() {
            activity.small_image = Some(p.small_image.clone()).filter(|s| !s.is_empty());
            activity.small_text = Some(p.small_text.clone()).filter(|s| !s.is_empty());
        }

        if let (Some(current), Some(max)) = (p.party_current, p.party_max) {
            activity.party_size = Some([current as i32, max as i32]);
            let id = if p.party_id.is_empty() {
                generate_party_id()
            } else {
                p.party_id.clone()
            };
            activity.party_id = Some(id);
        }

        if !p.buttons.is_empty() {
            activity.buttons = Some(
                p.buttons
                    .iter()
                    .map(|b| (b.label.clone(), b.url.clone()))
                    .collect(),
            );
        }

        activity
    }
}

/// Returns true when `value` looks like a Discord application id.
pub fn is_valid_client_id(value: &str) -> bool {
    let value = value.trim();
    (17..=20).contains(&value.len()) && value.bytes().all(|b| b.is_ascii_digit())
}

/// Validate a `large_image` / `small_image` value.
///
/// Discord accepts:
/// * external image URLs (`https://…`, `http://…`), which are proxied by Discord
///   and shown as `mp:{id}`,
/// * a `mp:{id}` media proxy reference,
/// * an uploaded application asset, referenced by asset name or asset id.
pub fn validate_image(value: &str) -> Result<(), String> {
    let value = value.trim();
    if value.is_empty() {
        return Ok(());
    }
    if value.chars().any(|c| c.is_control()) {
        return Err("contains control characters".into());
    }
    if value.len() > 300 {
        return Err("is longer than 300 characters".into());
    }
    let lower = value.to_ascii_lowercase();
    if lower.starts_with("https://") || lower.starts_with("http://") {
        let host = value
            .split("://")
            .nth(1)
            .and_then(|rest| rest.split('/').next())
            .unwrap_or("");
        if host.is_empty() || !host.contains('.') || host.len() < 4 {
            return Err("URL has no valid host".into());
        }
        return Ok(());
    }
    if lower.starts_with("mp:") {
        if value.len() <= 3 {
            return Err("media proxy reference is empty".into());
        }
        return Ok(());
    }
    if value.starts_with("spotify:") {
        // "spotify:{id}" works for listening activities, be permissive here.
        return Ok(());
    }
    if value.chars().any(|c| c.is_whitespace()) {
        return Err("asset names cannot contain spaces (upload an asset and use its name)".into());
    }
    Ok(())
}

/// Validate an external URL for buttons and clickable links.
pub fn validate_url(value: &str) -> Result<(), String> {
    let value = value.trim();
    if value.is_empty() {
        return Err("URL is empty".into());
    }
    if value.len() > MAX_URL {
        return Err(format!("URL is longer than {MAX_URL} characters"));
    }
    let Some((scheme, rest)) = value.split_once("://") else {
        return Err("URL must start with https://".into());
    };
    if !scheme.eq_ignore_ascii_case("https") && !scheme.eq_ignore_ascii_case("http") {
        return Err("only http:// and https:// URLs are allowed".into());
    }
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    if host.is_empty() || host.contains(' ') {
        return Err("URL has no valid host".into());
    }
    Ok(())
}

pub fn char_len(value: &str) -> usize {
    value.chars().count()
}

pub fn truncate_chars(value: &str, max: usize) -> &str {
    match value.char_indices().nth(max) {
        Some((idx, _)) => &value[..idx],
        None => value,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Profile {
        Profile {
            id: "gv-test".into(),
            label: "Helldiver".into(),
            client_id: "123456789012345678".into(),
            details: "SES Harbinger of Dawn".into(),
            state: "Super Helldive".into(),
            large_image: "https://example.com/icon.png".into(),
            party_current: Some(2),
            party_max: Some(4),
            ..Profile::default()
        }
    }

    #[test]
    fn valid_profile_has_no_issues() {
        let issues = sample().validate();
        assert!(issues.is_empty(), "{issues:?}");
    }

    #[test]
    fn client_id_validation() {
        assert!(is_valid_client_id("123456789012345678"));
        assert!(is_valid_client_id("1300000000000000100"));
        assert!(!is_valid_client_id(""));
        assert!(!is_valid_client_id("123"));
        assert!(!is_valid_client_id("12345678901234567a"));
        assert!(!is_valid_client_id("12345678901234567890123"));
        let mut p = sample();
        p.client_id = "abc".into();
        assert!(p.validate().iter().any(|i| i.contains("Client ID")));
    }

    #[test]
    fn validation_reports_too_long_fields() {
        let mut p = sample();
        p.details = "x".repeat(129);
        p.buttons = vec![Button {
            label: "y".repeat(33),
            url: "ftp://example.com".into(),
        }];
        let issues = p.validate();
        assert!(issues.iter().any(|i| i.contains("Details is 129")));
        assert!(issues.iter().any(|i| i.contains("Button 1 label is 33")));
        assert!(issues.iter().any(|i| i.contains("http:// and https://")));
    }

    #[test]
    fn validation_reports_party_issues() {
        let mut p = sample();
        p.party_current = Some(5);
        p.party_max = Some(3);
        assert!(p.validate().iter().any(|i| i.contains("impossible")));
        p.party_max = Some(1);
        p.party_current = Some(1);
        assert!(p.validate().iter().any(|i| i.contains("maximum size of 1")));
    }

    #[test]
    fn oversized_party_sizes_are_rejected_and_clamped() {
        let mut p = sample();
        p.party_current = Some(u32::MAX);
        p.party_max = Some(u32::MAX);
        assert!(p.validate().iter().any(|i| i.contains("at most")));
        let clamped = p.clamped();
        assert_eq!(clamped.party_current, Some(i32::MAX as u32));
        assert_eq!(clamped.party_max, Some(i32::MAX as u32));
        let activity = clamped.build_activity(unix_ms(), false);
        assert_eq!(activity.party_size, Some([i32::MAX, i32::MAX]));
    }

    #[test]
    fn image_validation() {
        assert!(validate_image("https://i.imgur.com/abc.png").is_ok());
        assert!(validate_image("1234567890123456789").is_ok());
        assert!(validate_image("my_asset").is_ok());
        assert!(validate_image("mp:1234567890").is_ok());
        assert!(validate_image("https://").is_err());
        assert!(validate_image("not a url with spaces").is_err());
    }

    #[test]
    fn clamp_limits_buttons_and_fields() {
        let mut p = sample();
        p.buttons = vec![
            Button {
                label: "A".into(),
                url: "https://a.example".into(),
            },
            Button {
                label: "B".into(),
                url: "https://b.example".into(),
            },
            Button {
                label: "C".into(),
                url: "https://c.example".into(),
            },
        ];
        p.details = "é".repeat(200);
        let c = p.clamped();
        assert_eq!(c.buttons.len(), 2);
        assert_eq!(char_len(&c.details), MAX_DETAILS);
        assert!(c.validate().is_empty());
    }

    #[test]
    fn builds_activity_payload() {
        let mut p = sample();
        p.start_time = 1_700_000_000_000;
        p.name_override = "Helldivers 2".into();
        p.party_id = "party-1".into();
        p.large_text = "Super Earth".into();
        p.buttons = vec![Button {
            label: "Site".into(),
            url: "https://example.com".into(),
        }];
        let activity = p.build_activity(unix_ms(), true);
        assert_eq!(activity.activity_type, None);
        assert_eq!(activity.name.as_deref(), Some("Helldivers 2"));
        // Stock Discord: the override is omitted from the payload.
        let stock = p.build_activity(unix_ms(), false);
        assert_eq!(stock.name, None);
        assert_eq!(activity.details.as_deref(), Some("SES Harbinger of Dawn"));
        assert_eq!(activity.start_timestamp, Some(1_700_000_000_000));
        assert_eq!(activity.end_timestamp, None);
        assert_eq!(activity.party_id.as_deref(), Some("party-1"));
        assert_eq!(activity.party_size, Some([2, 4]));
        assert_eq!(activity.large_text.as_deref(), Some("Super Earth"));
        assert_eq!(
            activity.buttons,
            Some(vec![(
                "Site".to_string(),
                "https://example.com".to_string()
            )])
        );
    }

    #[test]
    fn countdown_uses_finite_end() {
        let mut p = sample();
        p.activity_type = ActivityKind::Listening;
        p.timestamp_mode = TimestampMode::Countdown;
        p.countdown_duration_ms = 30 * 60 * 1000;
        p.start_time = unix_ms() - 10 * 60 * 1000;
        let activity = p.build_activity(unix_ms(), false);
        assert_eq!(activity.activity_type, Some(2));
        let start = activity.start_timestamp.unwrap();
        let end = activity.end_timestamp.unwrap();
        assert_eq!(end - start, 30 * 60 * 1000);
        assert!(end > unix_ms());
    }

    #[test]
    fn empty_party_id_is_generated() {
        let mut p = sample();
        p.party_id.clear();
        let a = p.build_activity(unix_ms(), false);
        let b = p.build_activity(unix_ms(), false);
        assert_eq!(a.party_id.as_deref().map(str::len), Some(32));
        assert_ne!(a.party_id, b.party_id);
    }

    #[test]
    fn serde_roundtrip_keeps_defaults_for_missing_fields() {
        let json = r#"{"client_id":"123456789012345678","details":"Hello"}"#;
        let p: Profile = serde_json::from_str(json).unwrap();
        assert_eq!(p.activity_type, ActivityKind::Playing);
        assert_eq!(p.timestamp_mode, TimestampMode::Elapsed);
        assert_eq!(p.details, "Hello");
    }
}

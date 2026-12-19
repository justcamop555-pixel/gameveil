//! Built-in example profiles so that new users have something to try in one
//! click.
//!
//! The templates deliberately use only fields Discord can render without
//! uploaded assets: images are referenced by URL and uploaded through the
//! media proxy when the profile is shown.

use crate::profile::{
    ActivityKind, Button, Profile, StatusDisplay, TimestampMode, now_rounded_minute,
};

/// Returns the built-in template profiles. Every profile gets a fresh id.
pub fn builtin_templates() -> Vec<Profile> {
    vec![
        helldivers(),
        spotify(),
        stellaris(),
        dev_log(),
        chess(),
        movie_night(),
    ]
}

fn base(label: &str, kind: ActivityKind) -> Profile {
    Profile {
        id: crate::profile::generate_id(),
        label: label.into(),
        client_id: crate::profile::DEFAULT_CLIENT_ID.into(),
        activity_type: kind,
        start_time: now_rounded_minute(),
        timestamp_mode: TimestampMode::Elapsed,
        ..Profile::default()
    }
}

fn helldivers() -> Profile {
    Profile {
        details: "SES Harbinger of Dawn".into(),
        state: "Super Helldive · Galactic East".into(),
        large_image: "https://i.imgur.com/4M7IWwP.png".into(),
        large_text: "Super Earth".into(),
        small_image: "https://i.imgur.com/fHyEMsl.png".into(),
        small_text: "Helldivers 2".into(),
        party_current: Some(2),
        party_max: Some(4),
        buttons: vec![Button {
            label: "Learn about Helldivers 2".into(),
            url: "https://www.helldivers2.com".into(),
        }],
        ..base("Helldivers 2", ActivityKind::Playing)
    }
}

fn spotify() -> Profile {
    Profile {
        name_override: "Spotify".into(),
        details: "Never Gonna Give You Up".into(),
        state: "Rick Astley".into(),
        status_display: StatusDisplay::Details,
        timestamp_mode: TimestampMode::Countdown,
        countdown_duration_ms: 3 * 60 * 60 * 1000,
        large_image: "https://i.imgur.com/6x9i9qB.png".into(),
        large_text: "Whenever You Need Somebody".into(),
        small_image: "https://i.imgur.com/4V0yu6a.png".into(),
        small_text: "Spotify".into(),
        ..base("Spotify", ActivityKind::Listening)
    }
}

fn stellaris() -> Profile {
    Profile {
        details: "Expanding the Terran Empire".into(),
        state: "Galaxy map · Playing tall".into(),
        large_image: "https://i.imgur.com/3Q2tN3Z.png".into(),
        large_text: "Stellaris".into(),
        ..base("Stellaris", ActivityKind::Playing)
    }
}

fn dev_log() -> Profile {
    Profile {
        name_override: "Visual Studio Code".into(),
        details: "Building GameVeil".into(),
        state: "Rust · Editing src/gui/editor.rs".into(),
        status_display: StatusDisplay::Details,
        timestamp_mode: TimestampMode::Countdown,
        countdown_duration_ms: 25 * 60 * 1000,
        large_image: "https://i.imgur.com/7cJ6LgH.png".into(),
        large_text: "Visual Studio Code".into(),
        small_image: "https://i.imgur.com/4V0yu6a.png".into(),
        small_text: "Pomodoro session".into(),
        buttons: vec![Button {
            label: "GameVeil on GitHub".into(),
            url: "https://github.com/gameveil/gameveil".into(),
        }],
        ..base("Visual Studio Code", ActivityKind::Playing)
    }
}

fn chess() -> Profile {
    Profile {
        details: "Rapid · 10+5".into(),
        state: "Waiting for an opponent".into(),
        large_image: "https://i.imgur.com/y8Qqv9o.png".into(),
        large_text: "Lichess".into(),
        party_current: Some(1),
        party_max: Some(2),
        ..base("Lichess", ActivityKind::Competing)
    }
}

fn movie_night() -> Profile {
    Profile {
        details: "The Rust Programming Language".into(),
        state: "Episode 12".into(),
        large_image: "https://i.imgur.com/4M7IWwP.png".into(),
        large_text: "Learning together".into(),
        ..base("Movie Night", ActivityKind::Watching)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn templates_are_valid_and_have_unique_ids() {
        let templates = builtin_templates();
        assert!(templates.len() >= 5);
        let mut ids = HashSet::new();
        for t in &templates {
            assert!(ids.insert(t.id.clone()), "duplicate id {}", t.id);
            let issues: Vec<_> = t
                .validate()
                .into_iter()
                .filter(|i| !i.contains("profile name"))
                .collect();
            // Templates use the placeholder client id, which is valid; any
            // remaining issue is a template bug.
            assert!(issues.is_empty(), "{}: {issues:?}", t.label);
            assert!(!t.display_name().is_empty());
        }
    }

    #[test]
    fn templates_use_fresh_ids_each_time() {
        let a = builtin_templates();
        let b = builtin_templates();
        assert_ne!(a[0].id, b[0].id);
    }
}

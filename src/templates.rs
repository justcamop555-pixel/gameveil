//! Built-in example profiles so that new users have something to try in one
//! click.
//!
//! The templates deliberately use only fields Discord can render without
//! uploaded assets: images are referenced by public URL and proxied by the
//! Discord desktop client when the profile is shown.

use crate::profile::{
    ActivityKind, Button, Profile, StatusDisplay, TimestampMode, now_rounded_minute,
};

// Stable, publicly reachable artwork URLs for the templates. (Older releases
// used Imgur links that have since been removed.)
const HELLDIVERS_LARGE: &str =
    "https://cdn.cloudflare.steamstatic.com/steam/apps/553850/header.jpg";
const HELLDIVERS_SMALL: &str = "https://cdn.cloudflare.steamstatic.com/steam/apps/553850/logo.png";
const SPOTIFY_LARGE: &str = "https://upload.wikimedia.org/wikipedia/commons/thumb/8/84/Spotify_icon.svg/500px-Spotify_icon.svg.png";
const SPOTIFY_SMALL: &str =
    "https://cdn.jsdelivr.net/gh/hfg-gmuend/openmoji@latest/color/618x618/1F3B5.png";
const STELLARIS_LARGE: &str = "https://cdn.cloudflare.steamstatic.com/steam/apps/281990/header.jpg";
const VSCODE_LARGE: &str =
    "https://raw.githubusercontent.com/microsoft/vscode/main/resources/linux/code.png";
const VSCODE_SMALL: &str =
    "https://cdn.jsdelivr.net/gh/hfg-gmuend/openmoji@latest/color/618x618/23F1.png";
const LICHESS_LARGE: &str = "https://lichess1.org/assets/logo/lichess-favicon-192.png";
const MOVIE_NIGHT_LARGE: &str =
    "https://images.unsplash.com/photo-1489599849927-2ee91cede3ba?w=600&q=80";

/// Replace the removed Imgur artwork that older GameVeil versions wrote into
/// the seeded template profiles. Only the exact legacy URLs are touched, so
/// artwork the user chose themselves is left alone.
pub fn migrate_legacy_artwork(profile: &mut Profile) {
    let label = profile.label.trim().to_ascii_lowercase();
    let small_text = profile.small_text.trim().to_ascii_lowercase();

    if profile.large_image == "https://i.imgur.com/4M7IWwP.png" {
        profile.large_image = if label.contains("movie") || label.contains("film") {
            MOVIE_NIGHT_LARGE.into()
        } else {
            HELLDIVERS_LARGE.into()
        };
    }
    if profile.large_image == "https://i.imgur.com/6x9i9qB.png" {
        profile.large_image = SPOTIFY_LARGE.into();
    }
    if profile.large_image == "https://i.imgur.com/3Q2tN3Z.png" {
        profile.large_image = STELLARIS_LARGE.into();
    }
    if profile.large_image == "https://i.imgur.com/7cJ6LgH.png" {
        profile.large_image = VSCODE_LARGE.into();
    }
    if profile.large_image == "https://i.imgur.com/y8Qqv9o.png" {
        profile.large_image = LICHESS_LARGE.into();
    }
    if profile.small_image == "https://i.imgur.com/fHyEMsl.png" {
        profile.small_image = HELLDIVERS_SMALL.into();
    }
    if profile.small_image == "https://i.imgur.com/4V0yu6a.png" {
        profile.small_image = if label.contains("spotify") || small_text == "spotify" {
            SPOTIFY_SMALL.into()
        } else {
            VSCODE_SMALL.into()
        };
    }
}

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
        large_image: HELLDIVERS_LARGE.into(),
        large_text: "Super Earth".into(),
        small_image: HELLDIVERS_SMALL.into(),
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
        large_image: SPOTIFY_LARGE.into(),
        large_text: "Whenever You Need Somebody".into(),
        small_image: SPOTIFY_SMALL.into(),
        small_text: "Spotify".into(),
        ..base("Spotify", ActivityKind::Listening)
    }
}

fn stellaris() -> Profile {
    Profile {
        details: "Expanding the Terran Empire".into(),
        state: "Galaxy map · Playing tall".into(),
        large_image: STELLARIS_LARGE.into(),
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
        large_image: VSCODE_LARGE.into(),
        large_text: "Visual Studio Code".into(),
        small_image: VSCODE_SMALL.into(),
        small_text: "Pomodoro session".into(),
        buttons: vec![Button {
            label: "GameVeil on GitHub".into(),
            url: "https://github.com/justcamop555-pixel/gameveil".into(),
        }],
        ..base("Visual Studio Code", ActivityKind::Playing)
    }
}

fn chess() -> Profile {
    Profile {
        details: "Rapid · 10+5".into(),
        state: "Waiting for an opponent".into(),
        large_image: LICHESS_LARGE.into(),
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
        large_image: MOVIE_NIGHT_LARGE.into(),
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
    fn templates_do_not_use_removed_imgur_artwork() {
        for template in builtin_templates() {
            for image in [&template.large_image, &template.small_image] {
                assert!(
                    !image.contains("i.imgur.com/4M7IWwP")
                        && !image.contains("i.imgur.com/6x9i9qB")
                        && !image.contains("i.imgur.com/4V0yu6a")
                        && !image.contains("i.imgur.com/3Q2tN3Z")
                        && !image.contains("i.imgur.com/7cJ6LgH")
                        && !image.contains("i.imgur.com/y8Qqv9o")
                        && !image.contains("i.imgur.com/fHyEMsl"),
                    "{} still uses removed artwork: {image}",
                    template.label
                );
            }
        }
    }

    #[test]
    fn legacy_template_artwork_is_migrated() {
        let mut hd = Profile::new("Helldivers 2");
        hd.large_image = "https://i.imgur.com/4M7IWwP.png".into();
        hd.small_image = "https://i.imgur.com/fHyEMsl.png".into();
        migrate_legacy_artwork(&mut hd);
        assert_eq!(hd.large_image, HELLDIVERS_LARGE);
        assert_eq!(hd.small_image, HELLDIVERS_SMALL);

        let mut movie = Profile::new("Movie Night");
        movie.large_image = "https://i.imgur.com/4M7IWwP.png".into();
        migrate_legacy_artwork(&mut movie);
        assert_eq!(movie.large_image, MOVIE_NIGHT_LARGE);

        let mut spotify = Profile::new("Spotify");
        spotify.small_image = "https://i.imgur.com/4V0yu6a.png".into();
        spotify.small_text = "Spotify".into();
        migrate_legacy_artwork(&mut spotify);
        assert_eq!(spotify.small_image, SPOTIFY_SMALL);

        let mut custom = Profile::new("My own profile");
        custom.large_image = "https://example.com/my-art.png".into();
        custom.small_image = "hero".into();
        migrate_legacy_artwork(&mut custom);
        assert_eq!(custom.large_image, "https://example.com/my-art.png");
        assert_eq!(custom.small_image, "hero");
    }

    #[test]
    fn templates_use_fresh_ids_each_time() {
        let a = builtin_templates();
        let b = builtin_templates();
        assert_ne!(a[0].id, b[0].id);
    }
}

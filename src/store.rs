//! Persistent storage for profiles and application settings.
//!
//! Layout of the data directory (by default the OS config directory, e.g.
//! `%APPDATA%\GameVeil` on Windows or `~/.config/GameVeil` on Linux):
//!
//! ```text
//! <data>/profiles/<id>.json   one file per profile
//! <data>/settings.json        application settings
//! ```

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize};

use crate::profile::{Profile, generate_id, is_valid_client_id};

/// Application settings that are not tied to a single profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Re-apply the selected profile automatically whenever Discord becomes
    /// available (startup, Discord restart, reconnect after an error).
    pub auto_reconnect: bool,
    /// Automatically start showing the last used profile on launch.
    pub auto_resume: bool,
    /// Id of the last profile selected in the UI.
    pub last_profile: Option<String>,
    /// Download and proxy external images through Discord instead of sending
    /// the URL as-is.
    pub proxy_images: bool,
    /// Send the profile's optional name override in the activity payload.
    /// Only Vencord / Equicord display it; stock Discord shows the application
    /// name instead, so this is off by default.
    pub send_name_override: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            auto_reconnect: true,
            auto_resume: false,
            last_profile: None,
            proxy_images: true,
            send_name_override: false,
        }
    }
}

/// Where GameVeil keeps its data.
#[derive(Debug, Clone)]
pub struct Store {
    root: PathBuf,
}

impl Store {
    /// Open the store in the user's config directory. If that is not
    /// available, fall back to `./gameveil-data`.
    pub fn open_default() -> Store {
        let root = default_data_dir().unwrap_or_else(|| PathBuf::from("gameveil-data"));
        Store::new(root)
    }

    pub fn new(root: impl Into<PathBuf>) -> Store {
        Store { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn profiles_dir(&self) -> PathBuf {
        self.root.join("profiles")
    }

    pub fn settings_path(&self) -> PathBuf {
        self.root.join("settings.json")
    }

    /// Load all profiles, sorted by id for a stable UI order. Corrupt files
    /// are skipped (they are left on disk untouched).
    pub fn load_profiles(&self) -> Vec<Profile> {
        let dir = self.profiles_dir();
        let Ok(entries) = fs::read_dir(&dir) else {
            return Vec::new();
        };
        let mut paths: Vec<PathBuf> = entries
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("json"))
            .collect();
        paths.sort();
        let mut profiles: Vec<Profile> = paths
            .iter()
            .filter_map(|path| fs::read_to_string(path).ok())
            .filter_map(|text| serde_json::from_str::<Profile>(&text).ok())
            .map(|p| p.clamped())
            .collect();
        for profile in &mut profiles {
            if profile.id.is_empty() {
                profile.id = generate_id();
            }
            if profile.label.is_empty() {
                profile.label = default_label(profile);
            }
        }
        // Drop duplicates that could appear if a file was copied by hand.
        let mut seen = std::collections::HashSet::new();
        profiles.retain(|p| seen.insert(p.id.clone()));
        // Present profiles alphabetically, with unnamed ones last.
        profiles.sort_by(|a, b| {
            let a_key = if a.label.trim().is_empty() {
                "~".to_string()
            } else {
                a.label.trim().to_lowercase()
            };
            let b_key = if b.label.trim().is_empty() {
                "~".to_string()
            } else {
                b.label.trim().to_lowercase()
            };
            a_key.cmp(&b_key).then_with(|| a.id.cmp(&b.id))
        });
        profiles
    }

    /// Save a profile. The file name is derived from the profile id; a
    /// profile whose id is missing gets a fresh one (and should be re-saved).
    pub fn save_profile(&self, profile: &Profile) -> Result<()> {
        if !is_safe_id(&profile.id) {
            bail!("profile id {:?} is not a safe file name", profile.id);
        }
        let dir = self.profiles_dir();
        fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
        let path = dir.join(format!("{}.json", profile.id));
        let text = serde_json::to_string_pretty(profile).context("serialising profile")?;
        write_atomic(&path, text.as_bytes())?;
        Ok(())
    }

    /// Delete a profile's file. Missing files are not an error.
    pub fn delete_profile(&self, id: &str) -> Result<()> {
        if !is_safe_id(id) {
            bail!("refusing to delete profile with unsafe id {id:?}");
        }
        let path = self.profiles_dir().join(format!("{id}.json"));
        match fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(err).with_context(|| format!("removing {}", path.display())),
        }
    }

    /// Load settings, falling back to defaults when missing or unreadable.
    pub fn load_settings(&self) -> Settings {
        fs::read_to_string(self.settings_path())
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn save_settings(&self, settings: &Settings) -> Result<()> {
        fs::create_dir_all(&self.root)
            .with_context(|| format!("creating {}", self.root.display()))?;
        let text = serde_json::to_string_pretty(settings).context("serialising settings")?;
        write_atomic(&self.settings_path(), text.as_bytes())?;
        Ok(())
    }

    /// Find a profile by id.
    pub fn find(&self, id: &str) -> Option<Profile> {
        self.load_profiles().into_iter().find(|p| p.id == id)
    }

    /// Find a profile whose label matches (case-insensitive), or whose id
    /// equals the argument.
    pub fn resolve(&self, query: &str) -> Option<Profile> {
        let profiles = self.load_profiles();
        let query_lower = query.to_lowercase();
        profiles
            .iter()
            .find(|p| p.id == query)
            .or_else(|| {
                profiles
                    .iter()
                    .find(|p| p.label.to_lowercase() == query_lower)
            })
            .or_else(|| {
                profiles
                    .iter()
                    .find(|p| p.label.to_lowercase().contains(&query_lower))
            })
            .cloned()
    }

    /// Write the built-in templates that are not present yet (matched by
    /// label + client id). Returns the number of profiles written.
    pub fn install_templates(&self) -> Result<usize> {
        let existing = self.load_profiles();
        let mut written = 0;
        for template in crate::templates::builtin_templates() {
            let present = existing.iter().any(|p| {
                p.label.eq_ignore_ascii_case(&template.label) && p.client_id == template.client_id
            });
            if !present {
                self.save_profile(&template)?;
                written += 1;
            }
        }
        Ok(written)
    }

    /// Load profiles, seeding the built-in templates on a completely empty
    /// store. Used by the CLI so every command works on a fresh install.
    pub fn load_or_seed(&self) -> Vec<Profile> {
        let profiles = self.load_profiles();
        if !profiles.is_empty() {
            return profiles;
        }
        let _ = self.install_templates();
        self.load_profiles()
    }
}

/// A human readable label used when the user left the name empty.
pub fn default_label(profile: &Profile) -> String {
    if !profile.label.trim().is_empty() {
        return profile.label.trim().to_string();
    }
    if is_valid_client_id(&profile.client_id) {
        profile.client_id.trim().to_string()
    } else {
        "Untitled activity".into()
    }
}

/// Only allow ids made of ASCII letters, digits, dash and underscore so they
/// can never escape the profiles directory.
pub fn is_safe_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Write `bytes` to `path` through a temporary file in the same directory so
/// that a crash can never leave a half-written profile behind.
fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let dir = path
        .parent()
        .ok_or_else(|| anyhow!("{} has no parent directory", path.display()))?;
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| anyhow!("{} has no file name", path.display()))?;
    let tmp = dir.join(format!(".{file_name}.tmp"));
    {
        let mut file =
            fs::File::create(&tmp).with_context(|| format!("creating {}", tmp.display()))?;
        file.write_all(bytes)
            .with_context(|| format!("writing {}", tmp.display()))?;
        file.sync_all().ok();
    }
    fs::rename(&tmp, path).with_context(|| format!("replacing {}", path.display()))?;
    Ok(())
}

/// The default data directory.
pub fn default_data_dir() -> Option<PathBuf> {
    if let Some(explicit) = std::env::var_os("GAMEVEIL_DATA_DIR").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(explicit));
    }
    config_dir().map(|dir| dir.join("GameVeil"))
}

/// Platform config directory without pulling in a dependency.
fn config_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("APPDATA")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    }
    #[cfg(target_os = "macos")]
    {
        std::env::var_os("HOME")
            .filter(|v| !v.is_empty())
            .map(|home| PathBuf::from(home).join("Library/Application Support"))
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::env::var_os("XDG_CONFIG_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME")
                    .filter(|v| !v.is_empty())
                    .map(|home| PathBuf::from(home).join(".config"))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_store(name: &str) -> Store {
        let dir = std::env::temp_dir().join(format!(
            "gameveil-test-{name}-{}-{}",
            std::process::id(),
            crate::profile::generate_id()
        ));
        Store::new(dir)
    }

    #[test]
    fn save_load_delete_roundtrip() {
        let store = temp_store("roundtrip");
        let mut profile = Profile::new("Test Profile");
        profile.details = "Doing things".into();
        profile.party_current = Some(1);
        profile.party_max = Some(4);
        store.save_profile(&profile).unwrap();

        let loaded = store.load_profiles();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0], profile.clamped());

        store
            .save_settings(&Settings {
                last_profile: Some(profile.id.clone()),
                auto_resume: true,
                ..Settings::default()
            })
            .unwrap();
        let settings = store.load_settings();
        assert_eq!(settings.last_profile.as_deref(), Some(profile.id.as_str()));
        assert!(settings.auto_resume);

        store.delete_profile(&profile.id).unwrap();
        assert!(store.load_profiles().is_empty());
        // Deleting again is fine.
        store.delete_profile(&profile.id).unwrap();
        let _ = fs::remove_dir_all(store.root());
    }

    #[test]
    fn rejects_unsafe_ids() {
        let store = temp_store("unsafe");
        for bad in ["../evil", "a/b", "a\\b", "", "with space", "ü"] {
            assert!(!is_safe_id(bad), "{bad:?} should be rejected");
            let mut p = Profile::new("x");
            p.id = bad.into();
            assert!(store.save_profile(&p).is_err());
            assert!(store.delete_profile(bad).is_err());
        }
        assert!(is_safe_id("gv-3f9a2c71b4e8"));
    }

    #[test]
    fn corrupt_files_are_skipped() {
        let store = temp_store("corrupt");
        fs::create_dir_all(store.profiles_dir()).unwrap();
        fs::write(store.profiles_dir().join("broken.json"), "{ not json").unwrap();
        let good = Profile::new("Good");
        store.save_profile(&good).unwrap();
        let loaded = store.load_profiles();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].id, good.id);
        let _ = fs::remove_dir_all(store.root());
    }

    #[test]
    fn resolve_by_id_label_and_substring() {
        let store = temp_store("resolve");
        let a = Profile::new("Minecraft");
        let mut b = Profile::new("Stardew Valley");
        b.details = "Farming".into();
        store.save_profile(&a).unwrap();
        store.save_profile(&b).unwrap();
        assert_eq!(store.resolve(&a.id).unwrap().id, a.id);
        assert_eq!(store.resolve("minecraft").unwrap().id, a.id);
        assert_eq!(store.resolve("stardew").unwrap().id, b.id);
        assert!(store.resolve("nothing like this").is_none());
        let _ = fs::remove_dir_all(store.root());
    }

    #[test]
    fn install_templates_is_idempotent() {
        let store = temp_store("templates");
        let first = store.install_templates().unwrap();
        assert!(first > 0);
        assert_eq!(store.install_templates().unwrap(), 0);
        assert_eq!(store.load_profiles().len(), first);
        let _ = fs::remove_dir_all(store.root());
    }

    #[test]
    fn settings_defaults() {
        let settings = Settings::default();
        assert!(settings.auto_reconnect);
        assert!(!settings.auto_resume);
        assert!(settings.proxy_images);
        assert!(!settings.send_name_override);
        assert!(settings.last_profile.is_none());
    }
}

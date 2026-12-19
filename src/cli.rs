//! Command line interface. Running `gameveil` without a subcommand opens the
//! desktop application; the subcommands below are headless helpers for
//! scripts, servers and troubleshooting.

use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use clap::{Parser, Subcommand};

use crate::discord::RpcClient;
use crate::discord::images::proxy_activity_images;
use crate::profile::{DEFAULT_CLIENT_ID, Profile, char_len, is_valid_client_id, unix_ms};
use crate::store::Store;

const AFTER_HELP: &str = "\
Examples:
  gameveil                              Open the desktop app
  gameveil list                         List saved profiles
  gameveil apply \"Helldivers 2\"         Show a profile until Ctrl+C
  gameveil apply \"Spotify\" --client-id 123456789012345678
  gameveil apply \"Spotify\" --dry-run    Print the activity payload
  gameveil doctor --client-id 123456789012345678
";

#[derive(Debug, Parser)]
#[command(
    name = "gameveil",
    version,
    about = "Create custom Discord game activity without running a game",
    after_help = AFTER_HELP
)]
pub struct Cli {
    /// Store profiles and settings in DIR instead of the default config directory
    #[arg(long, global = true, value_name = "DIR", env = "GAMEVEIL_DATA_DIR")]
    pub data_dir: Option<PathBuf>,

    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// List saved profiles
    List,
    /// Check a profile for problems without connecting to Discord
    Validate {
        /// Profile name, id, or part of the name
        profile: String,
    },
    /// Show a profile on Discord until interrupted with Ctrl+C
    Apply {
        /// Profile name, id, or part of the name
        profile: String,
        /// Discord Application ID to use instead of the profile's
        #[arg(long, value_name = "ID")]
        client_id: Option<String>,
        /// Do not upload external images through Discord's media proxy
        #[arg(long)]
        no_proxy: bool,
        /// Send the activity name override (Vencord/Equicord only)
        #[arg(long)]
        name_override: bool,
        /// Print the activity payload as JSON and exit without connecting
        #[arg(long)]
        dry_run: bool,
    },
    /// Test the connection to Discord and print the logged-in account
    Doctor {
        /// Application ID to handshake with
        #[arg(long, value_name = "ID")]
        client_id: Option<String>,
    },
}

/// Run a CLI subcommand and return the process exit code.
pub fn run(cli: Cli) -> ExitCode {
    let store = cli
        .data_dir
        .map(Store::new)
        .unwrap_or_else(Store::open_default);
    match cli.command {
        None => match crate::gui::run(cli_data_dir(&store)) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("error: could not start the GameVeil window: {err}");
                ExitCode::FAILURE
            }
        },
        Some(Command::List) => list(&store),
        Some(Command::Validate { profile }) => validate(&store, &profile),
        Some(Command::Apply {
            profile,
            client_id,
            no_proxy,
            name_override,
            dry_run,
        }) => apply(
            &store,
            &profile,
            client_id.as_deref(),
            no_proxy,
            name_override,
            dry_run,
        ),
        Some(Command::Doctor { client_id }) => doctor(&store, client_id.as_deref()),
    }
}

/// The GUI always wants an explicit data directory so it can reuse a store
/// created through the CLI; when none was given it uses the default location.
fn cli_data_dir(store: &Store) -> Option<PathBuf> {
    let default = Store::open_default();
    if store.root() != default.root() {
        Some(store.root().to_path_buf())
    } else {
        None
    }
}

fn list(store: &Store) -> ExitCode {
    let profiles = store.load_or_seed();
    if profiles.is_empty() {
        println!("No profiles found in {}", store.root().display());
        return ExitCode::SUCCESS;
    }
    println!(
        "{} profile{} in {}",
        profiles.len(),
        if profiles.len() == 1 { "" } else { "s" },
        store.root().display()
    );
    for profile in &profiles {
        println!();
        println!(
            "  {}  [{}]",
            display_label(profile),
            profile.activity_type.label()
        );
        println!("    id:        {}", profile.id);
        let id_note = if profile.client_id.trim() == DEFAULT_CLIENT_ID {
            " (example ID — replace before applying)"
        } else {
            ""
        };
        println!("    client id: {}{}", profile.client_id, id_note);
        if !profile.details.trim().is_empty() {
            println!("    details:   {}", profile.details.trim());
        }
        if !profile.state.trim().is_empty() {
            println!("    state:     {}", profile.state.trim());
        }
    }
    ExitCode::SUCCESS
}

fn validate(store: &Store, query: &str) -> ExitCode {
    let profile = match resolve_profile(store, query) {
        Ok(profile) => profile,
        Err(message) => {
            eprintln!("error: {message}");
            return ExitCode::FAILURE;
        }
    };
    let issues = profile_issues(&profile);
    println!("Profile: {} ({})", display_label(&profile), profile.id);
    if issues.is_empty() {
        println!("OK: this profile is ready to apply.");
        ExitCode::SUCCESS
    } else {
        println!(
            "Found {} problem{}:",
            issues.len(),
            if issues.len() == 1 { "" } else { "s" }
        );
        for issue in &issues {
            println!("  - {issue}");
        }
        ExitCode::FAILURE
    }
}

fn apply(
    store: &Store,
    query: &str,
    client_id_override: Option<&str>,
    no_proxy: bool,
    name_override: bool,
    dry_run: bool,
) -> ExitCode {
    let profile = match resolve_profile(store, query) {
        Ok(profile) => profile,
        Err(message) => {
            eprintln!("error: {message}");
            return ExitCode::FAILURE;
        }
    };

    let mut problems = base_issues(&profile);
    let client_id = match effective_client_id(client_id_override, &profile, dry_run) {
        Ok(id) => id,
        Err(message) => {
            problems.push(message);
            String::new()
        }
    };
    if !problems.is_empty() {
        eprintln!("error: “{}” can't be applied yet:", display_label(&profile));
        for problem in &problems {
            eprintln!("  - {problem}");
        }
        return ExitCode::FAILURE;
    }

    let activity = profile.build_activity(unix_ms(), name_override);
    let activity_json = activity.to_json().unwrap_or(serde_json::Value::Null);

    if dry_run {
        let output = serde_json::json!({
            "client_id": client_id,
            "proxy_images": !no_proxy,
            "send_name_override": name_override,
            "activity": activity_json,
        });
        match serde_json::to_string_pretty(&output) {
            Ok(text) => println!("{text}"),
            Err(err) => {
                eprintln!("error: could not render JSON: {err}");
                return ExitCode::FAILURE;
            }
        }
        return ExitCode::SUCCESS;
    }

    let mut client = match connect_or_report(&client_id) {
        Some(client) => client,
        None => return ExitCode::FAILURE,
    };

    apply_to_client(&mut client, &client_id, activity, no_proxy, &profile)
}

fn apply_to_client(
    client: &mut RpcClient,
    client_id: &str,
    mut activity: crate::discord::Activity,
    no_proxy: bool,
    profile: &Profile,
) -> ExitCode {
    if !no_proxy {
        let cdn_host = client.ready().cdn_host.clone();
        let warnings = proxy_activity_images(&mut activity, client_id, &cdn_host);
        for warning in &warnings {
            eprintln!("warning: {warning}");
        }
    }

    let activity_count = activity.to_json().map(|json| {
        let mut fields = Vec::new();
        for key in [
            "type",
            "details",
            "state",
            "timestamps",
            "assets",
            "party",
            "buttons",
        ] {
            if json.get(key).is_some() {
                fields.push(key);
            }
        }
        fields
    });
    if let Err(failure) = client.set_activity(&activity) {
        eprintln!("error: Discord rejected the activity: {failure}");
        return ExitCode::FAILURE;
    }

    println!(
        "Live on Discord as “{}” [{}] (application {client_id}).",
        display_label(profile),
        profile.activity_type.label()
    );
    if let Some(fields) = activity_count {
        println!("Activity fields sent: {}", fields.join(", "));
    }
    println!("Press Ctrl+C to clear the activity and exit.");
    let _ = std::io::stdout().flush();

    let stop = Arc::new(AtomicBool::new(false));
    {
        let stop = Arc::clone(&stop);
        if let Err(err) = ctrlc::set_handler(move || stop.store(true, Ordering::SeqCst)) {
            eprintln!("warning: could not install Ctrl+C handler: {err}");
        }
    }

    loop {
        if stop.load(Ordering::SeqCst) {
            match client.clear_activity() {
                Ok(()) => println!("\nActivity cleared. Goodbye!"),
                Err(failure) => eprintln!("\nwarning: could not clear the activity: {failure}"),
            }
            client.close();
            return ExitCode::SUCCESS;
        }
        if let Err(failure) = client.check_connection() {
            eprintln!("\nerror: {failure}");
            return ExitCode::FAILURE;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

fn doctor(store: &Store, client_id: Option<&str>) -> ExitCode {
    let profiles = store.load_or_seed();
    let chosen = client_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            std::env::var("GAMEVEIL_CLIENT_ID")
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        })
        .or_else(|| {
            profiles
                .iter()
                .map(|p| p.client_id.trim().to_string())
                .find(|id| is_valid_client_id(id) && id != DEFAULT_CLIENT_ID)
        });

    let Some(client_id) = chosen else {
        eprintln!(
            "error: no Application ID available. Pass --client-id <ID> or set GAMEVEIL_CLIENT_ID."
        );
        return ExitCode::FAILURE;
    };
    if !is_valid_client_id(&client_id) {
        eprintln!("error: “{client_id}” is not a valid Discord Application ID (17–20 digits).");
        return ExitCode::FAILURE;
    }
    if client_id == DEFAULT_CLIENT_ID {
        eprintln!(
            "error: “{client_id}” is the placeholder example ID. Use your own Application ID from https://discord.com/developers/applications."
        );
        return ExitCode::FAILURE;
    }

    match RpcClient::connect(&client_id) {
        Ok(mut client) => {
            let ready = client.ready();
            println!("Discord IPC is reachable via {}.", client.endpoint());
            println!("Handshake with application {client_id} succeeded.");
            if let Some(username) = &ready.username {
                println!("Logged in to Discord as @{username}.");
            }
            println!("External images would be uploaded via {}.", ready.cdn_host);
            client.close();
            println!("Doctor: everything looks good.");
            ExitCode::SUCCESS
        }
        Err(failure) => {
            eprintln!("error: {failure}");
            ExitCode::FAILURE
        }
    }
}

fn connect_or_report(client_id: &str) -> Option<RpcClient> {
    match RpcClient::connect(client_id) {
        Ok(client) => Some(client),
        Err(failure) => {
            eprintln!("error: {failure}");
            if matches!(failure.kind, crate::discord::RpcErrorKind::NotRunning) {
                eprintln!("hint: start the Discord desktop app and sign in, then try again.");
            }
            None
        }
    }
}

/// Find one profile by id, exact label, or case-insensitive substring.
fn resolve_profile(store: &Store, query: &str) -> Result<Profile, String> {
    let profiles = store.load_or_seed();
    if profiles.is_empty() {
        return Err(format!(
            "no profiles found in {} — run `gameveil` to create one, or check that the data directory is writable",
            store.root().display()
        ));
    }
    let query = query.trim();
    if query.is_empty() {
        return Err("profile name is empty".into());
    }
    if let Some(exact) = profiles.iter().find(|p| p.id == query) {
        return Ok(exact.clone());
    }
    let lower = query.to_lowercase();
    if let Some(exact) = profiles
        .iter()
        .find(|p| p.label.trim().to_lowercase() == lower)
    {
        return Ok(exact.clone());
    }
    let matches: Vec<&Profile> = profiles
        .iter()
        .filter(|p| p.label.to_lowercase().contains(&lower))
        .collect();
    match matches.as_slice() {
        [] => {
            let mut names: Vec<String> = profiles
                .iter()
                .map(|p| format!("“{}”", display_label(p)))
                .collect();
            names.sort();
            Err(format!(
                "no profile matches “{query}”. Available: {}",
                names.join(", ")
            ))
        }
        [only] => Ok((*only).clone()),
        many => {
            let names: Vec<String> = many
                .iter()
                .map(|p| format!("“{}” ({})", display_label(p), p.id))
                .collect();
            Err(format!(
                "“{query}” is ambiguous; it matches {}. Use the full name or id.",
                names.join(", ")
            ))
        }
    }
}

/// Resolve the Application ID to use for `apply`.
///
/// `allow_placeholder` is true for `--dry-run`, where no Discord connection is
/// made and previewing a profile that still ships the example ID is useful.
fn effective_client_id(
    override_id: Option<&str>,
    profile: &Profile,
    allow_placeholder: bool,
) -> Result<String, String> {
    if let Some(id) = override_id.map(str::trim).filter(|id| !id.is_empty()) {
        let id = validate_client_id_value(id.to_string())?;
        if id == DEFAULT_CLIENT_ID && !allow_placeholder {
            return Err(
                "the Application ID passed with --client-id is the placeholder example ID. Use your own Discord Application ID from https://discord.com/developers/applications."
                    .into(),
            );
        }
        return Ok(id);
    }
    let profile_id = profile.client_id.trim();
    if profile_id == DEFAULT_CLIENT_ID {
        if allow_placeholder {
            return Ok(profile_id.to_string());
        }
        return Err(
            "the profile still uses the placeholder example Application ID. Pass --client-id with your own Discord Application ID, or edit the profile in the app."
                .into(),
        );
    }
    validate_client_id_value(profile_id.to_string())
}

fn validate_client_id_value(id: String) -> Result<String, String> {
    if is_valid_client_id(&id) {
        Ok(id)
    } else {
        Err(format!(
            "“{id}” is not a valid Discord Application ID (17–20 digits). Find yours at https://discord.com/developers/applications."
        ))
    }
}

/// Hard problems with the profile's activity fields. The Application ID is
/// checked separately because `apply --client-id` and `--dry-run` can change
/// how (or whether) it is validated.
fn base_issues(profile: &Profile) -> Vec<String> {
    profile.validate()
}

/// Issues reported by `gameveil validate`: activity problems, a placeholder
/// Application ID, and over-long fields that the UI already limits.
fn profile_issues(profile: &Profile) -> Vec<String> {
    let mut issues = base_issues(profile);
    if profile.client_id.trim() == DEFAULT_CLIENT_ID {
        issues.push(
            "the profile still uses the placeholder example Application ID; replace it with your own Discord Application ID"
                .into(),
        );
    }
    if char_len(&profile.label) > 64 {
        issues.insert(
            0,
            format!(
                "Profile name is {} characters long; the limit is 64.",
                char_len(&profile.label)
            ),
        );
    }
    issues
}

fn display_label(profile: &Profile) -> String {
    if profile.label.trim().is_empty() {
        if profile.client_id.trim().is_empty() {
            "Untitled activity".into()
        } else {
            profile.client_id.trim().to_string()
        }
    } else {
        profile.label.trim().to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const REAL_ID: &str = "123456789012345678";

    fn profile_with(client_id: &str) -> Profile {
        Profile {
            client_id: client_id.into(),
            ..Profile::new("Demo")
        }
    }

    #[test]
    fn dry_run_may_preview_a_placeholder_profile() {
        let profile = profile_with(DEFAULT_CLIENT_ID);
        assert_eq!(
            effective_client_id(None, &profile, true).unwrap(),
            DEFAULT_CLIENT_ID
        );
        // A dry-run override is still checked for basic format.
        assert!(effective_client_id(Some("nope"), &profile, true).is_err());
    }

    #[test]
    fn applying_requires_a_real_application_id() {
        let placeholder = profile_with(DEFAULT_CLIENT_ID);
        let error = effective_client_id(None, &placeholder, false).unwrap_err();
        assert!(error.contains("placeholder"), "{error}");

        // --client-id rescues a profile that still has the example ID.
        assert_eq!(
            effective_client_id(Some(REAL_ID), &placeholder, false).unwrap(),
            REAL_ID
        );
        assert_eq!(
            effective_client_id(Some(&format!("  {REAL_ID}  ")), &placeholder, false).unwrap(),
            REAL_ID
        );

        // ...but passing the example ID as the override is still refused.
        let error = effective_client_id(Some(DEFAULT_CLIENT_ID), &placeholder, false).unwrap_err();
        assert!(error.contains("placeholder"), "{error}");
        // Nor is a malformed ID accepted.
        assert!(effective_client_id(Some("12345"), &placeholder, false).is_err());

        // A profile with its own ID needs no override; blank overrides fall back.
        let real = profile_with(REAL_ID);
        assert_eq!(effective_client_id(None, &real, false).unwrap(), REAL_ID);
        assert_eq!(
            effective_client_id(Some("   "), &real, false).unwrap(),
            REAL_ID
        );
        assert!(effective_client_id(None, &profile_with("12345"), false).is_err());
    }

    #[test]
    fn validate_reports_the_placeholder_but_an_override_clears_the_way() {
        let placeholder = profile_with(DEFAULT_CLIENT_ID);
        assert!(
            profile_issues(&placeholder)
                .iter()
                .any(|issue| issue.contains("placeholder"))
        );

        let real = profile_with(REAL_ID);
        assert!(
            !profile_issues(&real)
                .iter()
                .any(|issue| issue.contains("placeholder"))
        );
        // The override itself is valid for this profile.
        assert_eq!(
            effective_client_id(Some(REAL_ID), &placeholder, false).unwrap(),
            REAL_ID
        );
    }
}

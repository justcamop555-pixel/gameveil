<p align="center">
  <img src="assets/icon.svg" width="96" height="96" alt="GameVeil icon">
</p>

<h1 align="center">GameVeil</h1>

<p align="center">
  <strong>Create custom Discord game activity without actually running a game.</strong><br>
  A native Rust desktop app and headless CLI for crafting Discord Rich Presence.
</p>

<p align="center">
  <a href="LICENSE"><img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-34D77F.svg"></a>
  <a href="https://github.com/justcamop555-pixel/gameveil/releases/latest"><img alt="Download latest release" src="https://img.shields.io/github/v/release/justcamop555-pixel/gameveil?color=34D77F&label=download"></a>
  <a href="https://github.com/justcamop555-pixel/gameveil/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/justcamop555-pixel/gameveil/actions/workflows/ci.yml/badge.svg"></a>
  <img alt="Rust 1.85+" src="https://img.shields.io/badge/rust-1.85%2B-orange.svg">
  <img alt="Platforms: Windows, Linux, macOS" src="https://img.shields.io/badge/platform-Windows%20%7C%20Linux%20%7C%20macOS-4B5563.svg">
</p>

![GameVeil main window](docs/screenshots/main.png)

GameVeil is a small, open-source "presence studio": describe what you want Discord to show, preview it in a Discord-style card, and send it to your local Discord client over its IPC socket. No game, no bot token, no account password, and no patches to Discord — just a local Rich Presence session that you can start and stop whenever you like.

> **Heads-up:** on stock Discord, the activity name, icon and artwork come from the Discord **Application** you connect with. GameVeil makes it easy to build the presence, but to show *your own* game name and images you need a free Discord Application ID. See [Your own Application ID](#your-own-application-id).

---

## Contents

- [Features](#features)
- [Screenshots](#screenshots)
- [Installation](#installation)
- [Your own Application ID](#your-own-application-id)
- [Using the desktop app](#using-the-desktop-app)
- [Using the command line](#using-the-command-line)
- [Built-in templates](#built-in-templates)
- [Settings](#settings)
- [How activity data is displayed](#how-activity-data-is-displayed)
- [Images and artwork](#images-and-artwork)
- [Data storage](#data-storage)
- [Troubleshooting](#troubleshooting)
- [Limitations and notes](#limitations-and-notes)
- [Development](#development)
- [Architecture](#architecture)
- [Contributing](#contributing)
- [License and credits](#license-and-credits)

---

## Features

- **Desktop GUI** built with `eframe`/`egui`: custom-drawn dark interface with a live Discord-style preview, an "Activity check" panel, and a two-column profile editor.
- **Real Discord Rich Presence** over the official desktop IPC socket on Windows (named pipes `discord-ipc-0` … `discord-ipc-9`), Linux and macOS (including common Flatpak and Snap socket locations).
- **A hand-written, dependency-light RPC implementation** — framing, handshake, `SET_ACTIVITY`, clear, ping/pong, error and close-code handling are all in this repository.
- **Everything Rich Presence can show:**
  - Activity types: **Playing**, **Listening to**, **Watching**, **Competing in**.
  - **Details** and **State** text (up to 128 characters each).
  - **Timers**: none, elapsed since a start time, or a countdown.
  - **Artwork**: large and small images, each with hover text. Use a Discord Art Asset key or paste an external `https://` image URL.
  - **Party**: current / max size and an optional party ID (generated automatically when empty).
  - **Up to two buttons** with labels and URLs.
  - **Member-list display**: automatic, state, or details.
- **External image URLs**: paste an `http(s)://` image link and GameVeil sends it in the activity payload; Discord's desktop client proxies it through its own media proxy using your logged-in session. No image downloading or uploading happens inside GameVeil.
- **Profiles**: create, edit, delete, save and organise multiple activities. Everything is stored as readable JSON on your machine.
- **Six ready-made templates** to start from: Helldivers 2, Spotify, Stellaris, Visual Studio Code, Lichess and Movie Night. Templates are added as editable profiles and reuse your Application ID if you already entered one.
- **Reliable session handling**: automatic reconnect with exponential backoff, automatic re-apply after a connection drop, optional "Resume last activity on launch", and a retry button.
- **Live preview and validation**: see the card and catch problems (placeholder ID, too-long fields, bad URLs, party size issues, …) before going live.
- **Headless CLI**: `list`, `validate`, `apply`, `doctor`, plus `--dry-run` JSON output, per-invocation overrides and custom data directories. Control-C cleanly clears the activity and exits.
- **Polished desktop experience**: bundled Inter and JetBrains Mono fonts, custom icon, Windows version metadata, unsaved-changes prompts, confirmations, keyboard shortcut (`Ctrl+S`) and toast notifications.
- **Tested**: unit tests plus end-to-end tests that drive the real worker, framing, handshake, activity payloads and cleanup against a loopback mock Discord peer — no Discord installation required to run them.

## Screenshots

| Main window | Start from a template |
| --- | --- |
| ![Main window](docs/screenshots/main.png) | ![Template picker](docs/screenshots/templates.png) |

## Installation

### Pre-built binaries

Download the latest release from the [Releases page](https://github.com/justcamop555-pixel/gameveil/releases/latest), or use the direct links below (they always point to the latest published release):

| Platform | Download |
| --- | --- |
| Windows (x64) | [gameveil-windows-x64.zip](https://github.com/justcamop555-pixel/gameveil/releases/latest/download/gameveil-windows-x64.zip) |
| Linux (x64) | [gameveil-linux-x64.tar.gz](https://github.com/justcamop555-pixel/gameveil/releases/latest/download/gameveil-linux-x64.tar.gz) |
| macOS | [gameveil-macos.tar.gz](https://github.com/justcamop555-pixel/gameveil/releases/latest/download/gameveil-macos.tar.gz) |

Unzip the Windows archive to get `gameveil.exe`; extract the Linux/macOS archive with `tar -xzf <archive>` to get the `gameveil` executable.

Release builds are produced from this repository with `cargo build --release`. Tagged releases (`v*`) are built by GitHub Actions and attached to the Releases page. If you are building from source, see below.

### Build from source

You need a recent Rust toolchain (**Rust 1.85 or newer**, because GameVeil uses the 2024 edition).

```sh
git clone https://github.com/justcamop555-pixel/gameveil.git
cd gameveil
cargo build --release
```

The executable is written to `target/release/gameveil` (`gameveil.exe` on Windows). The GUI assets (icon, fonts) are embedded in the binary, so you can copy it anywhere.

You can also install it into Cargo's bin directory:

```sh
cargo install --path .
```

**Platform notes**

- **Windows**: MSVC toolchain recommended. Embedding the executable icon and version info uses the Windows SDK's `rc.exe` (installed with Visual Studio Build Tools); the build script looks it up automatically. Discord's default named pipe is used.
- **Linux**: install the usual GUI build dependencies for `eframe`/winit, for example on Debian/Ubuntu:

  ```sh
  sudo apt-get install -y libgtk-3-dev libxkbcommon-dev libxcb-render0-dev \
      libxcb-shape0-dev libxcb-xfixes0-dev libx11-dev libxi-dev libxcursor-dev libxrandr-dev
  ```

  GameVeil finds Discord's socket in `$XDG_RUNTIME_DIR`, `$TMPDIR`, `$TMP`, `$TEMP`, `/tmp`, the Snap directory and the Flatpak runtime directory.
- **macOS**: build with the standard toolchain (`cargo build --release`). GameVeil looks for Discord's socket under `$TMPDIR` and `/tmp`.

## Your own Application ID

Discord Rich Presence is tied to a **Discord Application**. The local Discord client decides what to display using the application id GameVeil sends during the RPC handshake — specifically, the application's **name**, its **icon**, and the **Art Assets** uploaded to it. GameVeil never asks for a bot token or password, and none is needed.

To get your own name and artwork on stock Discord:

1. Open the [Discord Developer Portal](https://discord.com/developers/applications) and sign in.
2. Click **New Application**, give it the name you want friends to see (for example `Helldivers 2`), and optionally upload an icon.
3. Open **Rich Presence → Art Assets** and upload your large/small images (for example `hero`, `badge`). Wait for Discord to process them. The **asset key** (the name you typed) is what you put in GameVeil's Large image / Small image fields.
4. Go to **General Information** and copy the **Application ID** (17–20 digits).
5. In GameVeil, paste it into **Application ID** and press Enter. When going live, GameVeil uses it for the handshake.

Important details:

- **Profile name vs. displayed title.** The profile name (for example "Helldivers 2") is a GameVeil label used in the sidebar and the preview. On stock Discord the title above your activity comes from the Discord Application's name. The editor and preview say so when you use the example ID.
- **The example ID.** Built-in profiles and templates use the placeholder `1300000000000000100`. GameVeil refuses to go live with it and offers to help you enter a real ID. **Go Live** opens the "Use your own Discord application" dialog when the current Application ID is missing or is still the placeholder.
- **Name override (Vencord/Equicord only).** Some modded clients support a custom `name` field in the activity payload. Enable **Settings → Send activity name override** to reveal an optional **Activity name override** field and send it. Stock Discord ignores or rejects this field, so it is off by default.
- **Your ID stays local.** Application IDs are public identifiers, but treat your Discord account and any tokens as private. GameVeil only talks to the local Discord client; it never asks for your Discord token.

## Using the desktop app

Run `gameveil` with no arguments to open the window (or `gameveil --data-dir <DIR>` to use a separate profile store).

1. **Pick or create a profile** in the left sidebar. The first launch seeds the six templates, saved locally.
2. **Fill in the editor cards:**
   - **Discord application** — Application ID, profile name, and (if enabled) an activity name override. The warning banner appears while the example ID is in use; **Use my ID** opens a guided dialog.
   - **Activity** — choose Playing / Listening to / Watching / Competing in, then set **Details** and **State**. Character counters show the Discord limits.
   - **Timer** — choose **No timer**, **Elapsed** or **Countdown**, then set when it started or how long it should last. Quick chips set common durations. Countdowns resume sensibly if they would otherwise have already expired.
   - **Artwork** — Large image / Small image can be an Art Asset key (`hero`) or an external image URL (`https://…`), each with hover text. External URLs are proxied by Discord's desktop client when you go live (see [Images and artwork](#images-and-artwork)).
   - **Party & buttons** — toggle "In a party", set current/max players, and optionally a party ID (leave it blank to generate one each time you go live). Add up to two buttons.
   - **Discord display** — what the member list shows beside your name (details, state or just the app name).
3. **Watch the preview column.** The Discord-style card updates as you type. The **Activity check** lists anything that would block or degrade going live; **Review** means there are notes but no hard errors.
4. **Go Live.** GameVeil connects to Discord and sends `SET_ACTIVITY` (including any external image URLs, which Discord proxies itself). The sidebar shows the connection and account; the header shows **Live on Discord** with **Stop** available.
5. **Edit while live.** The header turns **Save** into a normal action and offers **Update presence** when the draft differs from what is live. Saving alone does not push changes to Discord — click Update presence to send them.
6. **Stop** clears the activity on Discord and disconnects. Closing the window does the same during shutdown.

Other window details:

- **Delete** (red) removes the profile after confirmation. If it is live, its presence is cleared first.
- **Templates** opens the gallery; **+ New** creates a blank profile. Both reuse a valid non-example Application ID from the current draft so you don't have to paste it twice.
- **Unsaved changes**: switching profiles, closing the window, or starting another action with edits pending asks whether to save, discard, or keep editing.
- **Ctrl+S** saves the current profile (when it has unsaved changes).
- **Connection card** in the sidebar: Not connected, Connecting, Connected to Discord (with `@username` and endpoint), Discord unavailable with automatic retry, or See details on permanent failure (hover for the message).
- **Reconnect behaviour**: if Discord quits or restarts while you are live and automatic reconnect is on, GameVeil keeps the profile live, retries with backoff (2 s up to 15 s), and re-sends the activity as soon as it reconnects. "Retry now" appears during a retry wait.
- **Resume on launch** (off by default) goes live with the selected profile as soon as the window opens.

## Using the command line

The same binary is a CLI when given a subcommand:

```
gameveil [--data-dir <DIR>] [COMMAND]
```

| Command | What it does |
| --- | --- |
| `gameveil` | Open the desktop app |
| `gameveil list` | List saved profiles with ids, activity types and details |
| `gameveil validate <PROFILE>` | Check a profile offline; prints each issue and exits non-zero if any are found |
| `gameveil apply <PROFILE>` | Show the profile on Discord until Ctrl+C, then clear it |
| `gameveil doctor [--client-id <ID>]` | Handshake with Discord, print the account/endpoint/CDN host |

`<PROFILE>` can be a profile id, an exact name, or a unique case-insensitive part of a name. If several profiles match, the error lists the ids so you can be specific.

`apply` options:

| Option | Description |
| --- | --- |
| `--client-id <ID>` | Use this Discord Application ID instead of the profile's (useful for profiles still on the example ID) |
| `--name-override` | Send the profile's name override (Vencord/Equicord only) |
| `--dry-run` | Print the activity JSON that would be sent and exit without connecting |

Examples:

```sh
# Seed the default data directory and list the six templates
gameveil list

# Check a profile before using it
gameveil validate "Helldivers 2"

# Inspect the outgoing payload without needing Discord
gameveil apply "Helldivers 2" --dry-run

# Go live with your own Application ID until you press Ctrl+C
gameveil apply "Helldivers 2" --client-id 123456789012345678

# Override the payload's name field for a Vencord/Equicord client
gameveil apply "Spotify" --client-id 123456789012345678 --name-override

# Check the Discord connection (using --client-id, GAMEVEIL_CLIENT_ID, or
# the first profile that has a real Application ID)
gameveil doctor --client-id 123456789012345678

# Keep a separate set of profiles for testing
gameveil --data-dir ./dev-profiles list
```

Behaviour notes:

- External image URLs are passed through unchanged; Discord's desktop client uploads them to its media proxy using your logged-in session.
- On Ctrl+C it sends a null activity, closes the pipe and exits with status 0. If the activity is rejected, it reports Discord's reason and exits non-zero. `validate` checks are applied before connecting (including the placeholder-ID check).
- `doctor` does not set an activity; it only performs the handshake and closes the connection. If `--client-id` is omitted it tries `GAMEVEIL_CLIENT_ID`, then the first saved profile with a valid non-example ID.
- The global `--data-dir` option can also be set with the `GAMEVEIL_DATA_DIR` environment variable; it applies to the GUI as well (the GUI reads/writes the same store).

## Built-in templates

All six start with the placeholder Application ID; replace it with yours before going live. Templates added from the gallery inherit a valid non-example ID from your current profile.

| Template | Type | Highlights |
| --- | --- | --- |
| **Helldivers 2** | Playing | Party 2/4, button, large + small external artwork, elapsed timer |
| **Spotify** | Listening to | Details/state, 3-hour countdown, name override prepared, large + small external artwork, member-list text set to details |
| **Stellaris** | Playing | Elapsed timer, large external artwork with hover text |
| **Visual Studio Code** | Playing | 25-minute countdown, name override prepared, button, large + small external artwork, member-list text set to details |
| **Lichess** | Competing in | Party 1/2, large external artwork with hover text |
| **Movie Night** | Watching | Details/state, large external artwork with hover text |

Template artwork uses public image URLs and is only a starting point; for the most reliable results upload your own Art Assets to your Discord Application and use their keys. Profiles created by older GameVeil versions that still point at the removed Imgur template images are repaired automatically when loaded.

## Settings

Open **Settings** in the bottom-left of the sidebar. Changes are saved automatically.

| Setting | Default | What it does |
| --- | --- | --- |
| **Reconnect automatically** | On | While live, keep retrying and restore the activity if Discord disconnects or restarts. When off, a lost connection stops the activity. |
| **Resume last activity on launch** | Off | Go live with the selected profile as soon as the app starts. |
| **Send activity name override** | Off | Send the optional `name` field and show the Activity name override field. Only clients such as Vencord/Equicord display it; stock Discord shows the Application's name. |

Settings also show the current data directory with an **Open data folder** button, the app version, license, and a link to the source repository.

## How activity data is displayed

- **Discord limits** enforced by the editor: details, state, hover texts, name override and party ID up to 128 characters; button labels up to 32; URLs up to 512; at most two buttons; profile names up to 64 characters.
- **Discord's assets** can be referenced by Art Asset key (`hero`) or by external URL. Hover text is only sent when the matching image is present.
- **Party size** needs a maximum; the max must be at least the current size and greater than 1 (Discord doesn't show parties with a maximum of one). An "empty" activity with no details, state, image, timer or party is flagged so you don't go live with a blank card.
- **Inputs are trimmed and clamped** when saving; overlong text is truncated safely on character boundaries rather than splitting multi-byte characters.
- **The preview is an approximation** of Discord's card. Discord's exact layout varies by client version and platform; member-list display and the activity type may render differently in different Discord clients.

## Images and artwork

Discord's Rich Presence can show two kinds of artwork:

1. **Application Art Assets** — upload images to your application in the Developer Portal and reference them by key (for example `hero`). This is the most reliable option.
2. **External image URLs** — paste a public `http(s)://` link. GameVeil sends the URL unchanged in the activity payload; the Discord desktop client recognises it and uploads it to Discord's media proxy using your logged-in session, then displays it as `mp:…`. GameVeil itself never downloads or uploads images and never needs your Discord token.

Because Discord fetches external images itself, the URL must be publicly reachable and still exist. Removed Imgur images, private links, login walls, or hosts that block Discord's proxy will not render. For a fully reliable, offline-friendly profile, use uploaded Art Assets instead.

## Data storage

By default GameVeil stores data in a `GameVeil` folder inside your platform config directory:

| Platform | Default location |
| --- | --- |
| Windows | `%APPDATA%\GameVeil` |
| macOS | `~/Library/Application Support/GameVeil` |
| Linux | `$XDG_CONFIG_HOME/GameVeil` or `~/.config/GameVeil` |

Override it with `--data-dir <DIR>` or the `GAMEVEIL_DATA_DIR` environment variable. The GUI and CLI share the same store when given the same directory.

Inside the folder:

- `profiles/<id>.json` — one readable JSON file per profile. Unknown fields are ignored and missing fields get sensible defaults, so it is safe to hand-edit while GameVeil is closed (the GUI clamps invalid values when loading). Corrupt files are skipped rather than crashing the app.
- `settings.json` — the three settings above plus the selected profile id, so the app reopens where you left off.

Writes are atomic (temporary file then rename) so an interrupted save does not leave a half-written profile. GameVeil makes no telemetry, analytics, or HTTP requests of its own; it only talks to the local Discord desktop client over IPC. External image URLs are handed to Discord, which fetches them for display.

## Troubleshooting

| Symptom | Things to try |
| --- | --- |
| `Discord desktop app is not running (no IPC socket found)` | Start the **desktop** Discord app (not just the browser version), sign in, and wait for it to finish loading. On Linux, check whether Discord is a Flatpak/Snap install and that its socket directory is accessible. |
| `Discord did not respond in time (check that the Application ID belongs to a real application)` | The handshake timed out. Re-copy the Application ID from the Developer Portal; make sure it is 17–20 digits. Discord may silently ignore handshakes for made-up IDs. Restarting Discord can also clear a stuck pipe. |
| `Discord closed the connection (code 4000): Invalid Client ID — the Application ID was rejected…` | The Application ID is not valid or the application was deleted. Copy the ID from the Developer Portal's General Information page. |
| `Discord error 4000: Invalid Payload — Discord rejected the payload…` | Discord rejected a field. Try removing buttons or external images, check that the party size is valid, and make sure the image URLs are real `http(s)` URLs. |
| Activity is live but friends see the wrong name/icon | Stock Discord shows the Discord Application's name and icon. Use your own Application ID with the desired name/icon, or use a client that supports the name override. |
| Activity is live but artwork is missing | Art Asset keys must exist on your application (and finish processing) before use. External URLs are fetched by Discord itself, so make sure the link is public and the image has not been removed (Imgur's `removed.png` placeholder will not display). Try an Art Asset instead. |
| Discord shows "Unable to load parts of profile" | This toast comes from Discord, not GameVeil. Discord's log shows its own profile request being rate limited (`GET /users/…/profile [429]`) while the profile popout retries. GameVeil makes no HTTP requests and only sends `SET_ACTIVITY` over the local IPC pipe, so it cannot trigger a profile-fetch rate limit. Client mods can add to the problem: for example BetterDiscord's `ShowBadgesInChat` and `ShowConnections` plugins call Discord's `fetchProfile` for badges and connections. Close the profile popout, wait for the rate limit to reset or restart Discord, and if the toast persists temporarily disable those plugins to confirm. |
| Status says "Discord unavailable — Retrying automatically…" | Discord closed the connection. GameVeil is retrying every few seconds; start/open Discord and it will reconnect and re-apply automatically. Use **Retry now** to try immediately. |
| "Not connected — See details" after a rejection | Hover the connection card to see Discord's error. Fix the Application ID or settings and press **Go Live** again. |
| A profile I edited by hand shows up with defaults | Unknown fields are dropped and missing fields use defaults; invalid values are clamped. Check `gameveil validate <PROFILE>` for limits. |
| GUI fails to start (`could not start the GameVeil window`) | Update your graphics drivers; on Linux ensure X11/Wayland and the build dependencies above are installed. The CLI commands still work headlessly without a display. |
| Template images don't appear | Template URLs are public examples and may change or be rate-limited. Upload your own Art Assets or use your own image URLs. |

## Limitations and notes

- **Stock Discord controls the app name, icon and asset namespace.** GameVeil can't change that from the RPC side. See [Your own Application ID](#your-own-application-id).
- **Application IDs are not verified offline.** GameVeil checks that an ID is 17–20 digits and not the shipped placeholder. Whether Discord accepts it is only known when connecting; session handling and error messages reflect Discord's response.
- **One activity at a time.** A Discord IPC session is bound to one application ID. Going live with a different profile replaces the current presence; there is no multi-profile grid in one window. Likewise, running two GameVeil windows with the same Application ID makes them overwrite/clear each other's presence, so keep one window open.
- **Client mods and plugins.** GameVeil talks only to Discord's local RPC endpoint and does not patch Discord or use its HTTP API. Stock Discord and BetterDiscord show the Application's name and artwork normally; the optional name override is only honoured by clients such as Vencord/Equicord. BetterDiscord's own plugins (for example `ShowBadgesInChat` and `ShowConnections`) request profile data from Discord's HTTP API; rate limits or profile errors caused by those requests are independent of GameVeil.
- **Saving vs. updating.** Editing and saving a profile that is currently live does not push changes automatically — use **Update presence** so you stay in control of what is broadcast.
- **Timers are computed when the activity is sent.** Elapsed mode uses the configured start time if it is not in the future; countdown mode resets the end to "now + duration" if the stored countdown has already expired. Updating presence recalculates them.
- **Party ID** is generated randomly per apply when the field is empty; if you need a stable party ID across updates, enter one explicitly.
- **UI and OS support.** The GUI is built with `eframe`/`egui` and uses OpenGL (glow). Windows is the primary development and smoke-test platform; Linux and macOS are built and tested in CI, but platform-specific quirks in Discord clients/Flatpak/Snap setups can vary.
- **Templates and example art** use third-party URLs; they are illustrative and not required for the app to work.
- **Discord ToS.** GameVeil only talks to your own local Discord client using the same local RPC endpoint games use. Use it responsibly; automating a real game's presence is not the same as playing it, and some communities may have their own rules about fake activity.

## Development

```sh
cargo run                     # build and open the GUI
cargo run -- list             # run a CLI subcommand
cargo test                    # unit tests + end-to-end mock-Discord tests
cargo clippy --all-targets -- -D warnings
cargo fmt --check
cargo build --release
```

The test suite has two layers:

- **Unit tests** (`src/**`) cover the framing/protocol, RPC client state machine (using an in-memory fake peer), activity payload serialisation, profile validation and clamping, store persistence and template contents.
- **Integration tests** (`tests/ipc_e2e.rs`) start a mock Discord peer over TCP and drive the real `worker` thread through the real transport. They verify going live (including passing external image URLs unchanged in `SET_ACTIVITY`), permanent rejection of an invalid Application ID without retry loops, automatic reconnect after a dropped connection, and stopping (null activity + clean close). `tests/windows_pipe.rs` repeats the worker flow over a real Windows named pipe and checks that dropping a client cancels its overlapped reader and closes the pipe handle instead of leaking them.

### Developer environment variables and test hooks

| Variable | Used by | Purpose |
| --- | --- | --- |
| `GAMEVEIL_DATA_DIR` | GUI, CLI | Alternate data directory (same as `--data-dir`) |
| `GAMEVEIL_CLIENT_ID` | `gameveil doctor` | Fallback Application ID when `--client-id` is omitted |
| `GAMEVEIL_IPC_ENDPOINT` | transport | Override Discord endpoint discovery. `tcp://host:port` speaks the RPC protocol over TCP; any other value is treated as a named-pipe path (Windows) or Unix socket path. Used by the integration tests with a loopback mock peer. |

For a manual GUI smoke test without Discord you can run a small mock peer that accepts the handshake, returns a `READY` frame, and prints received `SET_ACTIVITY` payloads — that is exactly what the integration test harness does.

### Project layout

```
assets/            icon (SVG/PNG/ICO) and bundled fonts with their licenses
docs/screenshots/  images used in this README
src/
  main.rs          entry point: parse CLI, hand off to library
  lib.rs           public modules
  cli.rs           clap subcommands: list, validate, apply, doctor
  profile.rs       Profile model, validation, limits, activity payload builder
  store.rs         JSON persistence, settings, templates seeding
  templates.rs     the six built-in templates
  worker.rs        background presence worker (connect/retry/apply/clear)
  discord/
    protocol.rs    IPC frame format, opcodes, payload builders, error explanations
    transport.rs   platform sockets/pipes (overlapped I/O on Windows), reader thread, endpoint override
    client.rs      handshake, SET_ACTIVITY, clear, ping/pong, timeouts, errors
    activity.rs    Activity struct → Discord JSON
  gui/
    mod.rs         app state, actions, worker event handling, header, layout
    sidebar.rs     brand, profile list, connection card
    editor.rs      profile editor cards
    preview.rs     Discord-style preview card and Activity check
    modals.rs      Settings, Templates, confirm delete, unsaved prompt, App ID help
    theme.rs       palette, font setup, styling
    widgets.rs     custom-painted controls and helpers
build.rs           Windows icon/version resources via winresource
tests/ipc_e2e.rs   end-to-end worker tests against a loopback mock Discord
tests/windows_pipe.rs  Windows named-pipe regression tests (overlapped I/O, handle cleanup)
```

## Contributing

Contributions are welcome — bug reports, profile/template ideas, UI polish, and platform fixes especially. A good pull request:

1. Keeps the library boundaries clean (`discord` has no UI/CLI dependencies; `worker` owns the network/IPC thread; the GUI never blocks on Discord).
2. Adds or updates tests for behaviour changes; the mock peer in `tests/ipc_e2e.rs` makes it easy to test protocol and worker changes without Discord.
3. Passes `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, and `cargo test`.
4. Updates this README or screenshots when user-facing behaviour changes.

Please open an issue to discuss larger changes first. Be kind and constructive; this is a small hobby-friendly project.

## License and credits

GameVeil is released under the [MIT License](LICENSE).

- Built with [Rust](https://www.rust-lang.org/), [eframe/egui](https://github.com/emilk/egui), [clap](https://github.com/clap-rs/clap), [serde](https://serde.rs/), [image](https://github.com/image-rs/image), [windows-sys](https://github.com/microsoft/windows-rs), and [winresource](https://github.com/BenjaminRi/winresource).
- Bundled fonts: **Inter** (SIL Open Font License 1.1) and **JetBrains Mono** (SIL Open Font License 1.1). Their license files live beside the font files in `assets/fonts/`.
- Discord Rich Presence is a feature of Discord; GameVeil is an independent project and is not affiliated with or endorsed by Discord Inc.

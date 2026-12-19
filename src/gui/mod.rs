//! The GameVeil desktop application (built with eframe/egui).

mod editor;
mod modals;
mod preview;
mod sidebar;
mod theme;
mod widgets;

use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align, Align2, Color32, Context, Frame, Id, Key, Label, Layout, Margin, Order, RichText,
    ScrollArea, Sense, Stroke, Ui, ViewportCommand, vec2,
};

use crate::profile::{
    DEFAULT_CLIENT_ID, Profile, TimestampMode, generate_id, is_valid_client_id, now_rounded_minute,
    truncate_chars, unix_ms,
};
use crate::store::{Settings, Store, default_label, is_safe_id};
use crate::templates::builtin_templates;
use crate::worker::{self, WorkerEvent, WorkerHandle};

pub(crate) use crate::worker::ConnectionState;

const TOAST_TTL: Duration = Duration::from_secs(5);
const PREVIEW_COLUMN: f32 = 356.0;
const COLUMN_GAP: f32 = 20.0;
/// Fixed sidebar width including its horizontal margins.
const SIDEBAR_WIDTH: f32 = 252.0;

/// Launch the desktop GUI. Returns an error if eframe cannot start.
pub fn run(data_dir: Option<PathBuf>) -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("GameVeil")
            .with_app_id("gameveil")
            .with_inner_size([1280.0, 824.0])
            .with_min_inner_size([1120.0, 720.0])
            .with_icon(app_icon()),
        ..Default::default()
    };
    eframe::run_native(
        "GameVeil",
        options,
        Box::new(move |cc| Ok(Box::new(GameVeilApp::new(cc, data_dir)))),
    )
}

fn app_icon() -> egui::IconData {
    const ICON_PNG: &[u8] = include_bytes!("../../assets/icon.png");
    match image::load_from_memory(ICON_PNG) {
        Ok(image) => {
            let rgba = image.to_rgba8();
            let (width, height) = rgba.dimensions();
            egui::IconData {
                rgba: rgba.into_raw(),
                width,
                height,
            }
        }
        Err(_) => egui::IconData {
            rgba: vec![0x34, 0xD7, 0x7F, 0xFF],
            width: 1,
            height: 1,
        },
    }
}

/// Navigation that was interrupted by the unsaved-changes prompt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PendingNav {
    Select(String),
    New,
    Template(usize),
    Quit,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum PendingRequest {
    Apply { request_id: u64, auto: bool },
    Clear { request_id: u64, notify: bool },
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Modal {
    None,
    Templates,
    Settings,
    ConfirmDelete {
        id: String,
        label: String,
        live: bool,
    },
    UnsavedChanges {
        pending: PendingNav,
    },
    AppIdHelp {
        value: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ToastKind {
    Info,
    Success,
    Warning,
    Error,
}

#[derive(Debug, Clone)]
struct Toast {
    kind: ToastKind,
    message: String,
    created: Instant,
}

impl Toast {
    fn new(kind: ToastKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            created: Instant::now(),
        }
    }
}

/// UI actions collected while rendering and applied after the frame.
pub(crate) enum Action {
    SelectProfile(String),
    NewProfile,
    OpenTemplates,
    ApplyTemplate(usize),
    RequestDelete(String),
    ConfirmDelete,
    Save,
    GoLive,
    StopLive,
    OpenSettings,
    CloseModal,
    OpenPortal,
    OpenAppIdHelp,
    OpenDataDir,
    OpenRepo,
    SubmitAppId,
    UnsavedSave,
    UnsavedDiscard,
}

pub struct GameVeilApp {
    store: Store,
    settings: Settings,
    profiles: Vec<Profile>,
    templates: Vec<Profile>,
    selected_id: Option<String>,
    /// Working copy shown in the editor.
    draft: Profile,
    /// Last persisted version of the draft, used for dirty tracking.
    saved: Profile,

    modal: Modal,
    toast: Option<Toast>,

    worker: WorkerHandle,
    events: Receiver<WorkerEvent>,
    connection: ConnectionState,
    next_request: u64,
    pending: Option<PendingRequest>,
    /// The activity the user wants shown on Discord. Kept while reconnecting
    /// so that it can be restored automatically.
    desired_live: Option<Profile>,
    live_applied: bool,
    live_warnings: Vec<String>,

    focus_client_id: bool,
    startup_done: bool,
    allow_close: bool,
}

impl GameVeilApp {
    fn new(cc: &eframe::CreationContext<'_>, data_dir: Option<PathBuf>) -> Self {
        theme::setup(&cc.egui_ctx);

        let store = data_dir.map(Store::new).unwrap_or_else(Store::open_default);
        let mut settings = store.load_settings();
        let mut profiles = store.load_profiles();
        let mut first_run = false;

        if profiles.is_empty() {
            first_run = true;
            // Seed the sidebar with built-in examples on first launch.
            let _ = store.install_templates();
            profiles = store.load_profiles();
            if profiles.is_empty() {
                let fallback = Profile::new("My first activity");
                let _ = store.save_profile(&fallback);
                profiles.push(fallback);
            }
            sort_profiles(&mut profiles);
            settings.last_profile = profiles.first().map(|p| p.id.clone());
        }

        let selected = settings
            .last_profile
            .as_ref()
            .and_then(|id| profiles.iter().find(|p| &p.id == id).cloned())
            .or_else(|| profiles.first().cloned())
            .unwrap_or_else(|| {
                let mut fallback = Profile::new("My first activity");
                fallback.label = "My first activity".into();
                fallback
            });
        settings.last_profile = Some(selected.id.clone());

        let repaint_ctx = cc.egui_ctx.clone();
        let (worker, events) = worker::spawn(move || repaint_ctx.request_repaint());

        let toast = if first_run {
            Some(Toast::new(
                ToastKind::Info,
                "Welcome! Enter your Discord Application ID to go live, or explore the templates.",
            ))
        } else {
            None
        };

        Self {
            store,
            settings,
            profiles,
            templates: builtin_templates(),
            selected_id: Some(selected.id.clone()),
            draft: selected.clone(),
            saved: selected,
            modal: Modal::None,
            toast,
            worker,
            events,
            connection: ConnectionState::Disconnected,
            next_request: 1,
            pending: None,
            desired_live: None,
            live_applied: false,
            live_warnings: Vec::new(),
            focus_client_id: false,
            startup_done: false,
            allow_close: false,
        }
    }

    // ------------------------------------------------------------------
    // State helpers
    // ------------------------------------------------------------------

    fn is_dirty(&self) -> bool {
        self.draft != self.saved
    }

    fn modal_open(&self) -> bool {
        !matches!(self.modal, Modal::None)
    }

    fn new_request_id(&mut self) -> u64 {
        let id = self.next_request;
        self.next_request = self.next_request.wrapping_add(1).max(1);
        id
    }

    fn set_toast(&mut self, kind: ToastKind, message: impl Into<String>) {
        self.toast = Some(Toast::new(kind, message));
    }

    fn effective_live_label(&self) -> String {
        self.desired_live
            .as_ref()
            .map(|p| p.label.clone())
            .filter(|label| !label.trim().is_empty())
            .unwrap_or_else(|| "activity".into())
    }

    // ------------------------------------------------------------------
    // Startup and lifecycle
    // ------------------------------------------------------------------

    fn startup(&mut self) {
        if self.settings.auto_resume {
            self.try_go_live(true);
        } else {
            self.maybe_background_connect();
        }
    }

    fn maybe_background_connect(&mut self) {
        if self.desired_live.is_some() || self.pending.is_some() {
            return;
        }
        let id = self.draft.client_id.trim().to_string();
        if !is_valid_client_id(&id) || id == DEFAULT_CLIENT_ID {
            return;
        }
        match &self.connection {
            ConnectionState::Disconnected
            | ConnectionState::Error {
                retrying: false, ..
            } => {
                self.worker.connect(id);
                self.connection = ConnectionState::Connecting;
            }
            _ => {}
        }
    }

    fn handle_close_request(&mut self, ctx: &Context) {
        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_close && self.is_dirty() {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            if !matches!(self.modal, Modal::UnsavedChanges { .. }) {
                self.modal = Modal::UnsavedChanges {
                    pending: PendingNav::Quit,
                };
            }
        }
    }

    // ------------------------------------------------------------------
    // Persistence
    // ------------------------------------------------------------------

    fn upsert_profile(&mut self, profile: Profile) {
        if let Some(existing) = self.profiles.iter_mut().find(|p| p.id == profile.id) {
            *existing = profile;
        } else {
            self.profiles.push(profile);
        }
        sort_profiles(&mut self.profiles);
    }

    fn persist_settings(&mut self) {
        if let Err(err) = self.store.save_settings(&self.settings) {
            self.set_toast(ToastKind::Error, format!("Couldn't save settings: {err:#}"));
        }
    }

    /// Save the draft. Returns false (and shows a toast) when writing failed.
    fn save_draft(&mut self) -> bool {
        if self.draft.id.is_empty() || !is_safe_id(&self.draft.id) {
            self.draft.id = generate_id();
        }
        if self.draft.label.trim().is_empty() {
            self.draft.label = default_label(&self.draft);
        }
        let mut to_save = self.draft.clamped();
        if to_save.label.is_empty() {
            to_save.label = default_label(&to_save);
        }
        match self.store.save_profile(&to_save) {
            Ok(()) => {
                self.draft = to_save.clone();
                self.saved = to_save.clone();
                self.upsert_profile(to_save);
                self.selected_id = Some(self.draft.id.clone());
                self.settings.last_profile = Some(self.draft.id.clone());
                self.persist_settings();
                true
            }
            Err(err) => {
                self.set_toast(ToastKind::Error, format!("Couldn't save profile: {err:#}"));
                false
            }
        }
    }

    fn load_selected(&mut self, id: &str) {
        let Some(profile) = self.profiles.iter().find(|p| p.id == id).cloned() else {
            return;
        };
        self.selected_id = Some(profile.id.clone());
        self.draft = profile.clone();
        self.saved = profile;
        self.focus_client_id = false;
        self.settings.last_profile = Some(id.to_string());
        self.persist_settings();
        self.maybe_background_connect();
    }

    fn start_new_profile(&mut self) {
        let mut profile = Profile::new("New activity");
        // Reuse the user's real Application ID if they already set one.
        let current_id = self.draft.client_id.trim();
        if is_valid_client_id(current_id) && current_id != DEFAULT_CLIENT_ID {
            profile.client_id = current_id.to_string();
        }
        profile.start_time = unix_ms();
        let mut saved = profile.clone();
        if saved.label.trim().is_empty() {
            saved.label = default_label(&saved);
        }
        let persisted = match self.store.save_profile(&saved) {
            Ok(()) => {
                profile = saved.clone();
                true
            }
            Err(err) => {
                self.set_toast(
                    ToastKind::Error,
                    format!("Couldn't save the new profile: {err:#}"),
                );
                false
            }
        };
        self.draft = profile.clone();
        self.saved = profile.clone();
        self.selected_id = Some(profile.id.clone());
        self.upsert_profile(profile);
        self.settings.last_profile = Some(self.draft.id.clone());
        self.persist_settings();
        self.modal = Modal::None;
        if persisted {
            self.set_toast(ToastKind::Info, "Blank activity created. Make it yours.");
        }
        self.maybe_background_connect();
    }

    fn add_template(&mut self, index: usize) {
        let Some(template) = self.templates.get(index).cloned() else {
            return;
        };
        let mut profile = template;
        profile.id = generate_id();
        profile.start_time = now_rounded_minute();
        // Carry over the user's own Application ID when the template only has
        // the placeholder, so they don't have to paste it again.
        let current_id = self.draft.client_id.trim();
        if profile.client_id.trim() == DEFAULT_CLIENT_ID
            && is_valid_client_id(current_id)
            && current_id != DEFAULT_CLIENT_ID
        {
            profile.client_id = current_id.to_string();
        }
        let label = profile.label.clone();
        match self.store.save_profile(&profile) {
            Ok(()) => {
                self.draft = profile.clone();
                self.saved = profile.clone();
                self.selected_id = Some(profile.id.clone());
                self.upsert_profile(profile);
                self.settings.last_profile = Some(self.draft.id.clone());
                self.persist_settings();
                self.modal = Modal::None;
                self.focus_client_id = false;
                self.set_toast(ToastKind::Success, format!("Template added: {label}"));
                self.maybe_background_connect();
            }
            Err(err) => {
                self.set_toast(
                    ToastKind::Error,
                    format!("Couldn't add the template: {err:#}"),
                );
            }
        }
    }

    // ------------------------------------------------------------------
    // Presence control
    // ------------------------------------------------------------------

    /// Start (or update) the live activity. When `auto` is true this is the
    /// launch-time resume and failures are reported only when they are final.
    fn try_go_live(&mut self, auto: bool) {
        if self.pending.is_some() {
            return;
        }
        let client_id = self.draft.client_id.trim().to_string();
        if !is_valid_client_id(&client_id) || client_id == DEFAULT_CLIENT_ID {
            if auto {
                self.maybe_background_connect();
                return;
            }
            self.modal = Modal::AppIdHelp {
                value: String::new(),
            };
            return;
        }
        if auto && !self.draft.validate().is_empty() {
            self.maybe_background_connect();
            return;
        }
        if !self.save_draft() {
            return;
        }
        let issues = self.draft.validate();
        if !issues.is_empty() {
            self.set_toast(
                ToastKind::Error,
                format!("Can't go live yet: {}", issues[0]),
            );
            return;
        }
        self.send_apply(self.draft.clone(), auto);
    }

    fn send_apply(&mut self, snapshot: Profile, auto: bool) {
        let client_id = snapshot.client_id.trim().to_string();
        let activity = snapshot.build_activity(unix_ms(), self.settings.send_name_override);
        let request_id = self.new_request_id();
        self.desired_live = Some(snapshot);
        self.live_applied = false;
        self.live_warnings.clear();
        self.pending = Some(PendingRequest::Apply { request_id, auto });
        self.worker
            .apply(request_id, client_id, activity, self.settings.proxy_images);
    }

    fn stop_live(&mut self, notify: bool) {
        if matches!(self.pending, Some(PendingRequest::Apply { .. })) {
            return;
        }
        if self.desired_live.is_none() && !self.live_applied {
            return;
        }
        self.desired_live = None;
        self.live_applied = false;
        self.live_warnings.clear();
        let request_id = self.new_request_id();
        self.pending = Some(PendingRequest::Clear { request_id, notify });
        self.worker.clear(request_id);
    }

    fn drain_worker_events(&mut self) {
        while let Ok(event) = self.events.try_recv() {
            self.handle_worker_event(event);
        }
    }

    fn handle_worker_event(&mut self, event: WorkerEvent) {
        match event {
            WorkerEvent::State(state) => self.handle_connection_state(state),
            WorkerEvent::Applied {
                request_id,
                client_id: _,
                warnings,
            } => {
                let Some(PendingRequest::Apply {
                    request_id: expected,
                    auto,
                }) = self.pending.clone()
                else {
                    return;
                };
                if expected != request_id {
                    return;
                }
                self.pending = None;
                if self.desired_live.is_none() {
                    // The user stopped while the apply was in flight; clear.
                    self.live_applied = false;
                    return;
                }
                self.live_applied = true;
                self.live_warnings = warnings.clone();
                if !warnings.is_empty() {
                    let first = warnings.first().cloned().unwrap_or_default();
                    let extra = if warnings.len() > 1 {
                        format!(" (+{} more)", warnings.len() - 1)
                    } else {
                        String::new()
                    };
                    self.set_toast(
                        ToastKind::Warning,
                        format!("You're live, with a warning: {first}{extra}"),
                    );
                } else if auto {
                    self.set_toast(
                        ToastKind::Success,
                        format!(
                            "Connection restored — “{}” is live again.",
                            self.effective_live_label()
                        ),
                    );
                } else {
                    self.set_toast(
                        ToastKind::Success,
                        format!(
                            "You're live on Discord — “{}” is now showing.",
                            self.effective_live_label()
                        ),
                    );
                }
            }
            WorkerEvent::ApplyFailed {
                request_id,
                message,
                retryable,
                connection_lost,
            } => {
                let Some(PendingRequest::Apply {
                    request_id: expected,
                    auto,
                }) = self.pending.clone()
                else {
                    return;
                };
                if expected != request_id {
                    return;
                }
                self.pending = None;
                self.live_applied = false;
                let will_retry = retryable
                    && connection_lost
                    && self.settings.auto_reconnect
                    && self.desired_live.is_some();
                if will_retry {
                    if !auto {
                        self.set_toast(
                            ToastKind::Warning,
                            "Discord didn't accept the connection yet. GameVeil will keep trying and go live as soon as it connects.",
                        );
                    }
                } else {
                    self.desired_live = None;
                    self.set_toast(ToastKind::Error, format!("Couldn't go live: {message}"));
                }
            }
            WorkerEvent::Cleared { request_id } => {
                let Some(PendingRequest::Clear {
                    request_id: expected,
                    notify,
                }) = self.pending.clone()
                else {
                    return;
                };
                if expected != request_id {
                    return;
                }
                self.pending = None;
                self.live_applied = false;
                self.desired_live = None;
                if notify {
                    self.set_toast(ToastKind::Success, "Activity cleared from Discord.");
                }
            }
            WorkerEvent::ClearFailed {
                request_id,
                message,
                ..
            } => {
                let Some(PendingRequest::Clear {
                    request_id: expected,
                    notify,
                }) = self.pending.clone()
                else {
                    return;
                };
                if expected != request_id {
                    return;
                }
                self.pending = None;
                self.live_applied = false;
                if notify {
                    self.set_toast(
                        ToastKind::Warning,
                        format!("Activity stopped locally, but Discord didn't confirm: {message}"),
                    );
                }
            }
        }
    }

    fn handle_connection_state(&mut self, state: ConnectionState) {
        let was_connected = self.connection.is_connected();
        self.connection = state.clone();
        match state {
            ConnectionState::Connected { client_id, .. } => {
                if was_connected {
                    return;
                }
                // Restore a desired activity after a reconnect.
                if let Some(snapshot) = self.desired_live.clone() {
                    if !self.live_applied
                        && self.pending.is_none()
                        && self.settings.auto_reconnect
                        && snapshot.client_id.trim() == client_id
                    {
                        self.send_apply(snapshot, true);
                    }
                }
            }
            ConnectionState::Error { message, retrying } => {
                if was_connected {
                    self.live_applied = false;
                }
                if !retrying {
                    if self.pending.is_none() && self.desired_live.take().is_some() {
                        self.live_applied = false;
                        self.set_toast(
                            ToastKind::Error,
                            format!("Couldn't show your activity: {message}"),
                        );
                    } else if self.pending.is_none()
                        && self.desired_live.is_none()
                        && !was_connected
                    {
                        // Background connection attempt failed for good, e.g.
                        // Discord rejected the Application ID.
                        self.set_toast(
                            ToastKind::Error,
                            format!("Discord connection failed: {message}"),
                        );
                    }
                } else if self.desired_live.is_some() && !self.settings.auto_reconnect {
                    // Reconnecting is disabled: drop the desired activity.
                    self.desired_live = None;
                    self.live_applied = false;
                    self.worker.disconnect();
                    self.set_toast(
                        ToastKind::Warning,
                        "Connection to Discord was lost, so the activity was stopped.",
                    );
                } else if self.live_applied || was_connected {
                    self.live_applied = false;
                }
            }
            ConnectionState::Disconnected => {
                self.live_applied = false;
            }
            ConnectionState::Connecting => {}
        }
    }

    fn apply_settings_changes(&mut self) {
        self.persist_settings();
        if !self.settings.auto_reconnect {
            if let ConnectionState::Error { retrying: true, .. } = &self.connection {
                let had_activity = self.desired_live.take().is_some();
                self.live_applied = false;
                self.worker.disconnect();
                self.connection = ConnectionState::Disconnected;
                if had_activity {
                    self.set_toast(
                        ToastKind::Warning,
                        "Automatic reconnect is off, so the activity was stopped.",
                    );
                }
            }
        }
    }

    // ------------------------------------------------------------------
    // Action handling
    // ------------------------------------------------------------------

    fn handle_actions(&mut self, ctx: &Context, actions: Vec<Action>) {
        for action in actions {
            match action {
                Action::SelectProfile(id) => {
                    if self.selected_id.as_deref() == Some(id.as_str()) {
                        continue;
                    }
                    if self.is_dirty() {
                        self.modal = Modal::UnsavedChanges {
                            pending: PendingNav::Select(id),
                        };
                    } else {
                        self.load_selected(&id);
                    }
                }
                Action::NewProfile => {
                    if self.is_dirty() {
                        self.modal = Modal::UnsavedChanges {
                            pending: PendingNav::New,
                        };
                    } else {
                        self.start_new_profile();
                    }
                }
                Action::OpenTemplates => {
                    self.modal = Modal::Templates;
                }
                Action::ApplyTemplate(index) => {
                    if self.is_dirty() {
                        self.modal = Modal::UnsavedChanges {
                            pending: PendingNav::Template(index),
                        };
                    } else {
                        self.add_template(index);
                    }
                }
                Action::RequestDelete(id) => {
                    let Some(profile) = self.profiles.iter().find(|p| p.id == id) else {
                        continue;
                    };
                    let label = if profile.label.trim().is_empty() {
                        "Untitled activity".to_string()
                    } else {
                        profile.label.trim().to_string()
                    };
                    let live = self
                        .desired_live
                        .as_ref()
                        .is_some_and(|desired| desired.id == id);
                    self.modal = Modal::ConfirmDelete { id, label, live };
                }
                Action::ConfirmDelete => self.confirm_delete(),
                Action::Save => {
                    if self.save_draft() {
                        self.set_toast(ToastKind::Success, "Profile saved.");
                    }
                }
                Action::GoLive => self.try_go_live(false),
                Action::StopLive => self.stop_live(true),
                Action::OpenSettings => {
                    self.modal = Modal::Settings;
                }
                Action::CloseModal => {
                    self.modal = Modal::None;
                }
                Action::OpenPortal => {
                    ctx.open_url(egui::OpenUrl::new_tab(modals::portal_url()));
                }
                Action::OpenRepo => {
                    ctx.open_url(egui::OpenUrl::new_tab(modals::repo_url()));
                }
                Action::OpenAppIdHelp => {
                    self.modal = Modal::AppIdHelp {
                        value: String::new(),
                    };
                }
                Action::SubmitAppId => {
                    if let Modal::AppIdHelp { value } = &self.modal {
                        let trimmed = value.trim().to_string();
                        if is_valid_client_id(&trimmed) && trimmed != DEFAULT_CLIENT_ID {
                            self.modal = Modal::None;
                            self.draft.client_id = trimmed;
                            self.focus_client_id = false;
                            self.try_go_live(false);
                        }
                    }
                }
                Action::OpenDataDir => self.open_data_dir(),
                Action::UnsavedSave => {
                    if let Modal::UnsavedChanges { pending } = self.modal.clone() {
                        if self.save_draft() {
                            self.continue_pending(ctx, pending);
                        }
                    }
                }
                Action::UnsavedDiscard => {
                    if let Modal::UnsavedChanges { pending } = self.modal.clone() {
                        // Restore current profile's saved state before leaving.
                        self.continue_pending(ctx, pending);
                    }
                }
            }
        }
    }

    fn confirm_delete(&mut self) {
        let Modal::ConfirmDelete { id, label, live } = self.modal.clone() else {
            return;
        };
        if live {
            self.stop_live(false);
        }
        if let Err(err) = self.store.delete_profile(&id) {
            self.modal = Modal::None;
            self.set_toast(
                ToastKind::Error,
                format!("Couldn't delete the profile: {err:#}"),
            );
            return;
        }
        self.profiles.retain(|p| p.id != id);
        self.modal = Modal::None;

        if self.selected_id.as_deref() == Some(id.as_str()) {
            // Pick a neighbour, or create a fresh profile when none are left.
            if let Some(next) = self.profiles.first().cloned() {
                self.selected_id = Some(next.id.clone());
                self.draft = next.clone();
                self.saved = next;
            } else {
                let profile = Profile::new("My first activity");
                let mut saved = profile.clone();
                saved.label = default_label(&saved);
                let _ = self.store.save_profile(&saved);
                self.upsert_profile(saved.clone());
                self.selected_id = Some(saved.id.clone());
                self.draft = saved.clone();
                self.saved = saved;
            }
            self.settings.last_profile = self.selected_id.clone();
            self.persist_settings();
            self.focus_client_id = false;
        }
        self.set_toast(ToastKind::Success, format!("Profile “{label}” deleted."));
        self.maybe_background_connect();
    }

    fn continue_pending(&mut self, ctx: &Context, pending: PendingNav) {
        match pending {
            PendingNav::Select(id) => {
                self.modal = Modal::None;
                // If saving was declined the old draft is simply discarded.
                self.load_selected(&id);
            }
            PendingNav::New => {
                self.modal = Modal::None;
                self.start_new_profile();
            }
            PendingNav::Template(index) => {
                self.modal = Modal::None;
                self.add_template(index);
            }
            PendingNav::Quit => {
                self.modal = Modal::None;
                self.allow_close = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
    }

    fn open_data_dir(&mut self) {
        let root = self.store.root().to_path_buf();
        let _ = std::fs::create_dir_all(&root);
        let result = open_folder(&root);
        if let Err(err) = result {
            self.set_toast(
                ToastKind::Error,
                format!("Couldn't open {}: {err}", root.display()),
            );
        }
    }

    // ------------------------------------------------------------------
    // Rendering
    // ------------------------------------------------------------------

    fn show_sidebar(&mut self, ctx: &Context, actions: &mut Vec<Action>) {
        egui::SidePanel::left("gv_sidebar")
            .exact_width(SIDEBAR_WIDTH)
            .resizable(false)
            .frame(Frame::new().fill(theme::SIDEBAR).inner_margin(Margin {
                left: 12,
                right: 12,
                top: 16,
                bottom: 12,
            }))
            .show(ctx, |ui| {
                let live_id = self.desired_live.as_ref().map(|p| p.id.as_str());
                sidebar::show(
                    ui,
                    &self.profiles,
                    self.selected_id.as_deref(),
                    live_id,
                    &self.connection,
                    actions,
                );
            });
    }

    fn show_header(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let dirty = self.is_dirty();
        let pending_apply = matches!(self.pending, Some(PendingRequest::Apply { .. }));
        let pending_clear = matches!(self.pending, Some(PendingRequest::Clear { .. }));
        let live_active = self.desired_live.is_some();
        let live_matches_draft =
            live_active && self.desired_live.as_ref() == Some(&self.draft) && !dirty;
        let live_warnings = self.live_warnings.clone();

        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.label(
                    RichText::new("ACTIVITY BUILDER")
                        .font(theme::semibold(10.5))
                        .color(theme::ACCENT),
                );
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 9.0;
                    let raw_title = if self.draft.label.trim().is_empty() {
                        "Untitled activity"
                    } else {
                        self.draft.label.trim()
                    };
                    let title = truncate_chars(raw_title, 34);
                    ui.label(
                        RichText::new(title)
                            .font(theme::bold(24.0))
                            .color(theme::TEXT),
                    );
                    if dirty {
                        widgets::chip(ui, "Unsaved", theme::WARN_BG, theme::WARN);
                    } else {
                        widgets::chip(ui, "Saved", theme::CARD_ALT, theme::MUTED);
                    }
                    if self.live_applied {
                        let response = widgets::dot_chip(
                            ui,
                            "Live on Discord",
                            theme::ACCENT_DIM,
                            theme::ACCENT,
                            theme::ACCENT,
                        );
                        if !live_warnings.is_empty() {
                            response.on_hover_text(live_warnings.join("\n"));
                        }
                    }
                });
            });

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;

                // Primary action on the far right.
                let (label, enabled) = if pending_apply {
                    ("Applying…", false)
                } else if pending_clear {
                    ("Go Live", false)
                } else if live_active {
                    if self.live_applied && live_matches_draft {
                        ("Live", false)
                    } else if !self.live_applied {
                        ("Retry now", true)
                    } else {
                        ("Update presence", true)
                    }
                } else {
                    ("Go Live", true)
                };
                if widgets::button(ui, label, widgets::ButtonKind::Primary, enabled).clicked() {
                    actions.push(Action::GoLive);
                }

                // Stop button next to it when something is (or was) live.
                if live_active || pending_clear {
                    let stop_label = if pending_clear { "Stopping…" } else { "Stop" };
                    if widgets::button_ex(
                        ui,
                        stop_label,
                        widgets::ButtonKind::DangerGhost,
                        !pending_clear,
                        None,
                        38.0,
                        theme::semibold(13.5),
                        14.0,
                    )
                    .clicked()
                    {
                        actions.push(Action::StopLive);
                    }
                }

                // Save is only shown while there is something to save.
                if dirty
                    && widgets::button(ui, "Save", widgets::ButtonKind::Secondary, true)
                        .on_hover_text("Save this profile (Ctrl+S)")
                        .clicked()
                {
                    actions.push(Action::Save);
                }

                // Delete is deliberately quieter than the primary actions.
                if widgets::button_ex(
                    ui,
                    "Delete",
                    widgets::ButtonKind::DangerGhost,
                    true,
                    None,
                    38.0,
                    theme::medium(13.0),
                    12.0,
                )
                .on_hover_text("Delete this profile")
                .clicked()
                {
                    actions.push(Action::RequestDelete(self.draft.id.clone()));
                }
            });
        });
    }

    fn show_main(&mut self, ctx: &Context, actions: &mut Vec<Action>) {
        egui::CentralPanel::default()
            .frame(Frame::new().fill(theme::BG).inner_margin(Margin {
                left: 24,
                right: 24,
                top: 16,
                bottom: 14,
            }))
            .show(ctx, |ui| {
                theme::paint_ambient(ui);
                self.show_header(ui, actions);
                ui.add_space(10.0);

                let available_w = ui.available_width();
                let available_h = ui.available_height().max(200.0);
                let preview_w = PREVIEW_COLUMN
                    .min((available_w * 0.40).max(310.0))
                    .max(260.0);
                let editor_w = (available_w - preview_w - COLUMN_GAP).max(360.0);

                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = COLUMN_GAP;

                    // Editor column.
                    ui.allocate_ui_with_layout(
                        vec2(editor_w, available_h),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ScrollArea::vertical()
                                .id_salt("gv_editor_scroll")
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    ui.set_width((editor_w - 12.0).max(300.0));
                                    editor::show(
                                        ui,
                                        &mut self.draft,
                                        &self.settings,
                                        &mut self.focus_client_id,
                                        actions,
                                    );
                                });
                        },
                    );

                    // Preview column.
                    ui.allocate_ui_with_layout(
                        vec2(preview_w, available_h),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ScrollArea::vertical()
                                .id_salt("gv_preview_scroll")
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    ui.set_width((preview_w - 10.0).max(240.0));
                                    ui.horizontal(|ui| {
                                        widgets::section_label(ui, "Live preview");
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                ui.label(
                                                    RichText::new("Discord style")
                                                        .font(theme::regular(11.0))
                                                        .color(theme::FAINT),
                                                );
                                            },
                                        );
                                    });
                                    ui.add_space(2.0);
                                    preview::paint_activity_card(ui, &self.draft, &self.settings);
                                    ui.add_space(12.0);
                                    let issues = self.draft.validate();
                                    let notices = preview::notices(&self.draft, &self.settings);
                                    preview::check_card(
                                        ui,
                                        &self.draft,
                                        &self.settings,
                                        &issues,
                                        &notices,
                                    );
                                    preview::footnote(ui);
                                });
                        },
                    );
                });
            });
    }

    fn show_modal(&mut self, ctx: &Context, actions: &mut Vec<Action>) -> bool {
        let mut settings_changed = false;
        match &mut self.modal {
            Modal::None => {}
            Modal::Templates => {
                modals::templates(ctx, &self.templates, actions);
            }
            Modal::Settings => {
                settings_changed =
                    modals::settings(ctx, &mut self.settings, self.store.root(), actions);
            }
            Modal::ConfirmDelete { label, live, .. } => {
                let label = label.clone();
                let live = *live;
                modals::confirm_delete(ctx, &label, live, actions);
            }
            Modal::UnsavedChanges { pending } => {
                let pending = pending.clone();
                let label = if self.draft.label.trim().is_empty() {
                    "Untitled activity".to_string()
                } else {
                    self.draft.label.trim().to_string()
                };
                modals::unsaved(ctx, &label, &pending, actions);
            }
            Modal::AppIdHelp { value } => {
                modals::app_id_help(ctx, value, actions);
            }
        }
        settings_changed
    }

    fn show_toast(&mut self, ctx: &Context) {
        let Some(toast) = self.toast.clone() else {
            return;
        };
        let (color, border) = match toast.kind {
            ToastKind::Info => (theme::INFO, Color32::from_rgb(0x27, 0x3C, 0x5C)),
            ToastKind::Success => (theme::ACCENT, Color32::from_rgb(0x25, 0x55, 0x3E)),
            ToastKind::Warning => (theme::WARN, Color32::from_rgb(0x55, 0x43, 0x1E)),
            ToastKind::Error => (theme::DANGER, Color32::from_rgb(0x5C, 0x28, 0x2E)),
        };
        let mut dismiss = false;
        egui::Area::new(Id::new("gv_toast"))
            .order(Order::Foreground)
            .anchor(Align2::CENTER_BOTTOM, [0.0, -18.0])
            .interactable(true)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(Color32::from_rgb(0x17, 0x1E, 0x2B))
                    .stroke(Stroke::new(1.0_f32, border))
                    .corner_radius(12)
                    .inner_margin(Margin::symmetric(14, 10))
                    .shadow(egui::Shadow {
                        offset: [0, 8],
                        blur: 28,
                        spread: 0,
                        color: Color32::from_black_alpha(120),
                    })
                    .show(ui, |ui| {
                        ui.set_max_width(540.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 10.0;
                            let (dot_rect, _) =
                                ui.allocate_exact_size(vec2(8.0, 20.0), Sense::hover());
                            widgets::paint_dot(ui.painter(), dot_rect.center(), 4.0, color);
                            ui.add(
                                Label::new(
                                    RichText::new(&toast.message)
                                        .font(theme::regular(13.0))
                                        .color(theme::TEXT),
                                )
                                .wrap(),
                            );
                            if widgets::remove_button(ui).clicked() {
                                dismiss = true;
                            }
                        });
                    });
            });
        if dismiss {
            self.toast = None;
        }
    }

    fn handle_shortcuts(&mut self, ctx: &Context, actions: &mut Vec<Action>) {
        if self.modal_open() {
            return;
        }
        let save = ctx.input(|i| i.modifiers.command && i.key_pressed(Key::S));
        if save {
            actions.push(Action::Save);
        }
    }
}

impl eframe::App for GameVeilApp {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        if !self.startup_done {
            self.startup_done = true;
            self.startup();
        }

        self.handle_close_request(ctx);
        self.drain_worker_events();

        if let Some(toast) = &self.toast {
            if toast.created.elapsed() > TOAST_TTL {
                self.toast = None;
            }
        }

        let mut base_actions: Vec<Action> = Vec::new();
        if !self.modal_open() {
            self.handle_shortcuts(ctx, &mut base_actions);
        }

        self.show_sidebar(ctx, &mut base_actions);
        self.show_main(ctx, &mut base_actions);

        // Actions from the page are only applied when no modal is blocking it.
        if !self.modal_open() {
            let actions = std::mem::take(&mut base_actions);
            self.handle_actions(ctx, actions);
        }

        let mut modal_actions: Vec<Action> = Vec::new();
        let settings_changed = if self.modal_open() {
            let changed = self.show_modal(ctx, &mut modal_actions);
            if self.modal_open() && ctx.input(|i| i.key_pressed(Key::Escape)) {
                modal_actions.push(Action::CloseModal);
            }
            changed
        } else {
            false
        };
        if settings_changed {
            self.apply_settings_changes();
        }
        if !modal_actions.is_empty() {
            self.handle_actions(ctx, modal_actions);
        }

        self.show_toast(ctx);

        // Keep timers and relative-time UI ticking while they are relevant.
        if self.toast.is_some() {
            ctx.request_repaint_after(Duration::from_millis(250));
        } else if self.draft.timestamp_mode != TimestampMode::Hidden {
            ctx.request_repaint_after(Duration::from_millis(500));
        }
    }
}

impl Drop for GameVeilApp {
    fn drop(&mut self) {
        // Clears the activity and closes the IPC connection if still connected.
        self.worker.shutdown();
    }
}

fn sort_profiles(profiles: &mut [Profile]) {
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
}

fn open_folder(path: &std::path::Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        std::process::Command::new("explorer")
            .arg(path)
            .spawn()
            .map(|_| ())
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(path)
            .spawn()
            .map(|_| ())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(path)
            .spawn()
            .map(|_| ())
    }
}

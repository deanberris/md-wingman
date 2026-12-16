//! The main window: the editor (or its preview) on the left, the assistant
//! sidebar on the right, and a thin status bar underneath.

use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{EditorState, InputEvent};
use gpui_kit::component::resizable::{
    ResizablePanelEvent, ResizableState, h_resizable, resizable_panel,
};
use gpui_kit::component::{ActiveTheme as _, Selectable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::assistant::{Assistant, Connection, ServiceStatus, auth_mode_from_env};
use crate::document::{Document, word_count};
use crate::jev::{Grader, Jev};
use crate::settings::Settings;
use crate::{NewFile, Open, Save, SaveAs, TogglePreview};

/// The narrowest and widest the assistant pane can be dragged to.
const SIDEBAR_MIN: f32 = 280.;
const EDITOR_MIN: f32 = 360.;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewMode {
    Raw,
    Preview,
}

/// Starts the assistant on a connection. Runs off the UI thread, since it
/// can block.
pub type StartAssistant = Arc<dyn Fn(Connection) -> Result<Assistant, String> + Send + Sync>;

/// What the workspace talks to outside itself. The app uses the real ones;
/// tests swap in fakes, so they need no Claude login, TypeSafe key, Keychain
/// or settings file.
pub struct Services {
    /// Starts the assistant, again whenever the model provider changes.
    pub start_assistant: StartAssistant,
    /// Where the model provider's token is kept.
    pub tokens: Arc<dyn crate::provider::TokenStore>,
    pub grader: Arc<dyn Grader>,
    /// The settings to start with, and whether changes are written back to
    /// the settings file. `None` reads the file.
    pub settings: Option<Settings>,
    pub persist_settings: bool,
    /// Looks at Claude Code for the setup wizard.
    pub probe: Arc<dyn crate::setup::SetupProbe>,
    /// Finds and installs new versions.
    pub updates: Arc<dyn crate::update::UpdateSource>,
}

impl Services {
    pub fn real() -> Self {
        Services {
            start_assistant: Arc::new(Assistant::start),
            tokens: Arc::new(crate::provider::KeychainTokens),
            grader: Arc::new(Jev),
            settings: None,
            persist_settings: true,
            probe: Arc::new(crate::setup::SystemProbe),
            updates: Arc::new(crate::update::GitHub),
        }
    }
}

pub struct Workspace {
    focus_handle: FocusHandle,
    editor: Entity<EditorState>,
    document: Document,
    pub(crate) mode: ViewMode,
    pub(crate) preview: crate::preview::Preview,
    /// The folder of Markdown files the document is one of.
    pub(crate) project: crate::files::Project,
    dirty: bool,
    pub(crate) assistant: Option<Assistant>,
    pub(crate) service_status: ServiceStatus,
    start: StartAssistant,
    pub(crate) tokens: Arc<dyn crate::provider::TokenStore>,
    /// Bumped on every (re)start, so only the latest start counts.
    assistant_generation: u64,
    /// The model provider panel, while it's open.
    pub(crate) provider_panel: Option<crate::provider::ProviderPanel>,
    /// A message for the status bar, such as a save error.
    pub(crate) notice: Option<SharedString>,
    pub(crate) runs: Vec<crate::runs::TaskRun>,
    pub(crate) next_run_id: usize,
    pub(crate) settings: Settings,
    pub(crate) findings: Vec<crate::findings::Finding>,
    pub(crate) next_finding_id: u64,
    /// The fact-checks under the cursor at the last look, to re-render the
    /// sidebar only when they change.
    cursor_claims: Vec<u64>,
    /// The editor/assistant split.
    split: Entity<ResizableState>,
    pub(crate) continuous: crate::continuous::Continuous,
    pub(crate) review: crate::review::Review,
    /// The TypeSafe key panel, while it's open.
    pub(crate) key_input: Option<Entity<gpui_kit::component::input::InputState>>,
    /// The appearance panel's font choices, while it's open.
    pub(crate) font_choices: Option<crate::appearance::FontChoices>,
    /// The Markdown quick reference is open in the Assistant pane.
    pub(crate) show_guide: bool,
    pub(crate) grader: Arc<dyn Grader>,
    /// The setup wizard, while it's open.
    pub(crate) setup: Option<crate::setup::SetupWizard>,
    pub(crate) probe: Arc<dyn crate::setup::SetupProbe>,
    pub(crate) updates: crate::updater::Updates,
    persist_settings: bool,
    /// A save prompt is up, before quitting or closing the window.
    asking_to_save: bool,
    /// The user agreed to close the window, so let it close.
    close_confirmed: bool,
    _subscriptions: Vec<Subscription>,
}

impl Workspace {
    pub fn new(path: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::with_services(path, Services::real(), window, cx)
    }

    pub fn with_services(
        path: Option<PathBuf>,
        services: Services,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let editor = cx.new(|cx| {
            EditorState::new(window, cx)
                .language("markdown")
                .line_number(false)
                .folding(false)
                .indent_guides(false)
                .soft_wrap(true)
                .placeholder("Start writing…")
        });
        let split = cx.new(|_| ResizableState::default());
        let subscriptions = vec![
            cx.subscribe_in(&editor, window, Self::on_editor_event),
            // The editor doesn't announce cursor moves, so watch it for the
            // sidebar's "at the cursor" section.
            cx.observe(&editor, |this, _, cx| this.cursor_claims_changed(cx)),
            // Follow the system's light or dark mode, when asked to.
            cx.observe_window_appearance(window, |this, window, cx| {
                this.apply_appearance(window, cx)
            }),
            cx.subscribe(&split, |this, split, _: &ResizablePanelEvent, cx| {
                // Remember the assistant pane's share of the width.
                let sizes = split.read(cx).sizes().clone();
                let total: f32 = sizes.iter().map(|s| f32::from(*s)).sum();
                if let (Some(last), true) = (sizes.last(), total > 0.) {
                    this.settings.assistant_fraction = f32::from(*last) / total;
                    this.save_settings(cx);
                }
            }),
        ];

        let (settings, settings_error) = match services.settings {
            Some(settings) => (settings, None),
            None => {
                let loaded = Settings::load();
                log::info!(
                    "settings from {}",
                    Settings::path().map_or("(nowhere)".into(), |p| p.display().to_string())
                );
                loaded
            }
        };
        if let Some(e) = &settings_error {
            log::warn!("{e}");
        }
        crate::logging::apply_settings(&settings);
        crate::logging::log_settings(&settings);
        let project = crate::files::Project::new(&editor, window, cx);
        let mut this = Self {
            focus_handle: cx.focus_handle(),
            editor,
            document: Document::untitled(),
            mode: ViewMode::Raw,
            preview: crate::preview::Preview::new(cx),
            project,
            dirty: false,
            assistant: None,
            service_status: ServiceStatus::Starting,
            start: services.start_assistant,
            tokens: services.tokens,
            assistant_generation: 0,
            provider_panel: None,
            notice: None,
            runs: Vec::new(),
            next_run_id: 1,
            settings,
            findings: Vec::new(),
            next_finding_id: 1,
            cursor_claims: Vec::new(),
            split,
            continuous: Default::default(),
            review: Default::default(),
            key_input: None,
            font_choices: None,
            show_guide: false,
            grader: services.grader,
            setup: None,
            probe: services.probe,
            updates: crate::updater::Updates::new(services.updates),
            persist_settings: services.persist_settings,
            asking_to_save: false,
            close_confirmed: false,
            _subscriptions: subscriptions,
        };
        crate::quit::register(window.window_handle(), cx.weak_entity(), cx);
        let weak = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            weak.update(cx, |ws, cx| ws.should_close(window, cx))
                .unwrap_or(true)
        });
        this.apply_appearance(window, cx);
        match path {
            // A folder: the project to work in.
            Some(path) if path.is_dir() => this.open_project(path, cx),
            Some(path) => {
                this.restore_project(cx);
                this.open_path(path, window, cx);
            }
            None => this.restore_project(cx),
        }
        if settings_error.is_some() {
            this.notice = settings_error.map(Into::into);
        } else if let Some(crashed) = crate::logging::take_crash_notice() {
            // Only a note in the status bar: nothing pops up.
            this.notice = Some(crashed.into());
        }
        this.prepare_jev(cx);
        this.start_assistant(None, cx);
        this.start_update_checks(cx);
        // First launch, or Claude Code wasn't signed in last time: show what
        // to set up, in the Assistant pane, with the editor still focused.
        if !this.settings.setup_done {
            this.open_setup(cx);
        }
        this.editor.update(cx, |state, cx| state.focus(window, cx));
        this
    }

    /// How the assistant should reach a model: `WINGMAN_AUTH` if it's set,
    /// otherwise the model provider from the settings, otherwise Claude.
    pub(crate) fn wanted_connection(&self) -> Option<crate::provider::ProviderSettings> {
        match auth_mode_from_env() {
            Some(_) => None,
            None => Some(self.settings.provider.clone()).filter(|p| p.enabled),
        }
    }

    /// Starts the assistant in the background. `token` is the provider's
    /// token when it's already in hand; otherwise it's read from the
    /// Keychain, off the UI thread, here at launch or when the provider was
    /// just changed, never in the middle of writing.
    fn start_assistant(&mut self, token: Option<String>, cx: &mut Context<Self>) {
        self.assistant_generation += 1;
        let generation = self.assistant_generation;
        let provider = self.wanted_connection();
        log::info!(
            "starting the assistant ({})",
            provider
                .as_ref()
                .map_or("Claude".to_string(), |p| p.display_name())
        );
        let started = std::time::Instant::now();
        let start = self.start.clone();
        let tokens = self.tokens.clone();
        let start = cx.background_executor().spawn(async move {
            let connection = match provider {
                None => Connection::Claude(auth_mode_from_env().unwrap_or_default()),
                Some(settings) => {
                    let token = match token {
                        Some(token) => Some(token),
                        None => tokens.load(settings.kind.keychain_account()).map_err(|e| {
                            format!(
                                "Couldn't read the model provider's token from md-wingman's keychain: {e}"
                            )
                        })?,
                    };
                    if let (Some(owner), None) = (settings.kind.key_owner(), &token) {
                        return Err(format!(
                            "There's no {owner} API key saved. Add one in Assistant ▸ Model Provider…."
                        ));
                    }
                    Connection::Provider { settings, token }
                }
            };
            start(connection)
        });
        cx.spawn(async move |this, cx| {
            let result = start.await;
            let _ = this.update(cx, |this, cx| {
                if this.assistant_generation != generation {
                    return;
                }
                match result {
                    Ok(assistant) => {
                        log::info!(
                            "assistant ready in {:?}: service {}, {:?} sign-in",
                            started.elapsed(),
                            assistant.info.version,
                            assistant.info.auth
                        );
                        this.service_status = ServiceStatus::Ready(assistant.info.clone());
                        this.assistant = Some(assistant);
                    }
                    Err(message) => {
                        log::error!("assistant unavailable: {message}");
                        this.service_status = ServiceStatus::Failed(message)
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Stops the assistant and starts it again, as after the model provider
    /// changed. Whatever it was working on is cancelled.
    pub(crate) fn restart_assistant(&mut self, token: Option<String>, cx: &mut Context<Self>) {
        self.cancel_all_runs(cx);
        // Dropping it stops the service.
        self.assistant = None;
        self.service_status = ServiceStatus::Starting;
        self.start_assistant(token, cx);
        cx.notify();
    }

    /// The document's text changed: keep the preview up with it while it
    /// is showing. Out of sight, it catches up when it's switched to.
    fn document_changed(&mut self, cx: &mut Context<Self>) {
        if self.mode == ViewMode::Preview {
            self.sync_preview(cx);
        }
        self.links_changed(cx);
    }

    /// Re-renders the sidebar when the fact-checks under the cursor (or
    /// the preview's selection) are different ones.
    pub(crate) fn cursor_claims_changed(&mut self, cx: &mut Context<Self>) {
        let claims = self.claims_at_cursor(cx);
        if claims != self.cursor_claims {
            self.cursor_claims = claims;
            cx.notify();
        }
    }

    fn on_editor_event(
        &mut self,
        _: &Entity<EditorState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let InputEvent::Change = event {
            self.document_changed(cx);
            let dirty = self.document.is_dirty(&self.text(cx));
            if dirty != self.dirty {
                self.set_dirty(dirty);
                window.set_window_title(&self.title());
            }
            self.reconcile_findings(cx);
            self.continuous_edited(cx);
            self.review_edited(cx);
            cx.notify();
        }
    }

    pub(crate) fn text(&self, cx: &App) -> String {
        self.editor.read(cx).value().to_string()
    }

    pub(crate) fn document_path(&self) -> Option<PathBuf> {
        self.document.path().map(PathBuf::from)
    }

    pub(crate) fn is_dirty(&self) -> bool {
        self.dirty
    }

    pub(crate) fn editor(&self) -> &Entity<EditorState> {
        &self.editor
    }

    pub fn title(&self) -> String {
        let dirty = if self.dirty { " •" } else { "" };
        format!("{}{dirty} — md-wingman", self.document.display_name())
    }

    pub(crate) fn set_notice(&mut self, notice: impl Into<SharedString>, cx: &mut Context<Self>) {
        let notice = notice.into();
        // Everything the status bar tells the writer goes in the log too.
        log::info!(target: "notice", "{notice}");
        self.notice = Some(notice);
        cx.notify();
    }

    pub(crate) fn open_path(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        match Document::open(&path) {
            Ok((doc, text)) => {
                log::info!("opened {} ({})", path.display(), wingman_log::text(&text));
                self.document = doc;
                self.editor
                    .update(cx, |state, cx| state.set_value(text, window, cx));
                self.set_dirty(false);
                self.document_changed(cx);
                self.notice = None;
                window.set_window_title(&self.title());
                self.load_claims(cx);
                self.continuous_baseline(cx);
                self.reset_review(cx);
                cx.notify();
            }
            Err(e) => {
                log::error!("couldn't open {}: {e}", path.display());
                self.set_notice(format!("Couldn't open {}: {e}", path.display()), cx)
            }
        }
    }

    /// Loads text as if it had been opened from a file, for tests.
    #[cfg(test)]
    pub(crate) fn set_text_for_test(
        &mut self,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.editor.update(cx, |state, cx| {
            state.set_value(text.to_string(), window, cx)
        });
        self.document = Document::untitled();
        self.set_dirty(false);
        self.document_changed(cx);
        self.continuous_baseline(cx);
        cx.notify();
    }

    /// The editor and assistant panes' widths, for tests.
    #[cfg(test)]
    pub(crate) fn split_sizes(&self, cx: &App) -> Vec<f32> {
        self.split
            .read(cx)
            .sizes()
            .iter()
            .map(|s| f32::from(*s))
            .collect()
    }

    fn save_to(&mut self, path: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.text(cx);
        let moved = path.is_some();
        match self.document.save(&text, path.as_deref()) {
            Ok(()) => {
                if moved {
                    // Fact-checks follow the document to its new name.
                    self.save_claims(cx);
                }
                self.set_dirty(false);
                // The project hears of the file's new headings and links.
                self.links_changed(cx);
                self.read_project(cx);
                log::info!(
                    "saved {} ({})",
                    self.document.display_name(),
                    wingman_log::text(&text)
                );
                self.notice = Some(format!("Saved {}", self.document.display_name()).into());
                window.set_window_title(&self.title());
                cx.notify();
            }
            Err(e) => {
                log::error!("couldn't save {:?}: {e}", path);
                self.set_notice(format!("Couldn't save: {e}"), cx)
            }
        }
    }

    fn on_new(&mut self, _: &NewFile, window: &mut Window, cx: &mut Context<Self>) {
        if self.dirty {
            self.set_notice(
                "Save or discard your changes before starting a new document",
                cx,
            );
            return;
        }
        self.document = Document::untitled();
        self.editor
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.load_claims(cx);
        self.continuous_baseline(cx);
        self.reset_review(cx);
        self.set_dirty(false);
        self.document_changed(cx);
        window.set_window_title(&self.title());
        cx.notify();
    }

    fn on_open(&mut self, _: &Open, window: &mut Window, cx: &mut Context<Self>) {
        if self.dirty {
            self.set_notice("Save your changes before opening another file", cx);
            return;
        }
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Open".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(mut paths))) = paths.await else {
                return;
            };
            let Some(path) = paths.pop() else { return };
            let _ = this.update_in(cx, |this, window, cx| this.open_path(path, window, cx));
        })
        .detach();
    }

    fn on_save(&mut self, _: &Save, window: &mut Window, cx: &mut Context<Self>) {
        self.save(window, cx).detach();
    }

    fn on_save_as(&mut self, _: &SaveAs, window: &mut Window, cx: &mut Context<Self>) {
        self.save_as(window, cx).detach();
    }

    /// Saves to the document's file, or asks where for an untitled one.
    /// Resolves to whether it saved.
    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Task<bool> {
        if self.document.path().is_some() {
            self.save_to(None, window, cx);
            Task::ready(!self.dirty)
        } else {
            self.save_as(window, cx)
        }
    }

    /// Asks where to save, then saves there. Resolves to whether it saved;
    /// cancelling the dialog doesn't.
    fn save_as(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Task<bool> {
        let dir = self
            .document
            .path()
            .and_then(|p| p.parent())
            .map(PathBuf::from)
            .or_else(|| self.project.root.clone())
            .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from("."));
        let name = match self.document.path() {
            Some(_) => self.document.display_name(),
            None => "Untitled.md".into(),
        };
        let path = cx.prompt_for_new_path(&dir, Some(&name));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(path))) = path.await else {
                return false;
            };
            this.update_in(cx, |this, window, cx| {
                this.save_to(Some(path), window, cx);
                !this.dirty
            })
            .unwrap_or(false)
        })
    }

    fn set_dirty(&mut self, dirty: bool) {
        self.dirty = dirty;
        crate::quit::set_unsaved(dirty);
    }

    /// Before quitting or closing: with unsaved changes, asks whether to
    /// save them. Resolves to true when it's fine to go on (saved, or the
    /// user chose Don't Save), false when the user cancelled or the save
    /// didn't happen.
    pub(crate) fn confirm_discard(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<bool> {
        if !self.dirty {
            return Task::ready(true);
        }
        if self.asking_to_save {
            // Already asking; let that answer decide.
            return Task::ready(false);
        }
        self.asking_to_save = true;
        let message = format!(
            "Do you want to save the changes you made to “{}”?",
            self.document.display_name()
        );
        let answer = window.prompt(
            PromptLevel::Warning,
            &message,
            Some("Your changes will be lost if you don't save them."),
            &[
                PromptButton::ok("Save"),
                PromptButton::new("Don't Save"),
                PromptButton::cancel("Cancel"),
            ],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let go_on = match answer.await {
                Ok(0) => match this.update_in(cx, |this, window, cx| this.save(window, cx)) {
                    Ok(saved) => saved.await,
                    Err(_) => false,
                },
                Ok(1) => true,
                _ => false,
            };
            let _ = this.update(cx, |this, _| this.asking_to_save = false);
            go_on
        })
    }

    /// The window's close button: closes at once when nothing is unsaved,
    /// otherwise asks first and closes once the user says so.
    fn should_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.dirty || self.close_confirmed {
            return true;
        }
        let answer = self.confirm_discard(window, cx);
        cx.spawn_in(window, async move |this, cx| {
            if answer.await {
                let _ = this.update_in(cx, |this, window, _| {
                    this.close_confirmed = true;
                    window.remove_window();
                });
            }
        })
        .detach();
        false
    }

    fn on_toggle_preview(
        &mut self,
        _: &TogglePreview,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_mode(
            match self.mode {
                ViewMode::Raw => ViewMode::Preview,
                ViewMode::Preview => ViewMode::Raw,
            },
            window,
            cx,
        );
    }

    pub(crate) fn set_mode(&mut self, mode: ViewMode, window: &mut Window, cx: &mut Context<Self>) {
        self.mode = mode;
        match mode {
            ViewMode::Raw => self.editor.update(cx, |state, cx| state.focus(window, cx)),
            ViewMode::Preview => {
                // Open the preview where the writing was going on.
                let cursor = self.editor.read(cx).selected_range().start;
                let line = line_at(&self.text(cx), cursor);
                self.reveal_in_preview(line, crate::preview::Align::Nearest, cx);
                window.focus(&self.focus_handle, cx)
            }
        }
        cx.notify();
    }

    fn render_toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        // In a project, where the file is in it.
        let name = match self.document_in_project() {
            Some(rel) => rel.display().to_string(),
            None => self.document.display_name(),
        };
        let files = self.project.root.is_some();
        h_flex()
            .h(px(40.))
            .px_4()
            .gap_3()
            .items_center()
            .border_b_1()
            .border_color(theme.border)
            .child(
                div()
                    .flex_1()
                    .text_sm()
                    .font_family(theme.mono_font_family.clone())
                    .text_color(theme.muted_foreground)
                    .child(if self.dirty {
                        format!("{name} •")
                    } else {
                        name
                    }),
            )
            .child(
                h_flex()
                    .gap_1()
                    .when(files, |row| {
                        row.child(
                            Button::new("toggle-files")
                                .label("Files")
                                .small()
                                .ghost()
                                .selected(self.settings.show_files)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.on_toggle_files(&crate::ToggleFiles, window, cx)
                                })),
                        )
                    })
                    .when(self.mode == ViewMode::Preview, |row| {
                        row.child(
                            Button::new("toggle-outline")
                                .label("Outline")
                                .small()
                                .ghost()
                                .selected(self.settings.preview_outline)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.on_toggle_outline(&crate::ToggleOutline, window, cx)
                                })),
                        )
                    })
                    .child(
                        Button::new("mode-raw")
                            .label("Raw")
                            .small()
                            .when(self.mode == ViewMode::Raw, |b| b.primary())
                            .when(self.mode != ViewMode::Raw, |b| b.ghost())
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.set_mode(ViewMode::Raw, window, cx)
                            })),
                    )
                    .child(
                        Button::new("mode-preview")
                            .label("Preview")
                            .small()
                            .when(self.mode == ViewMode::Preview, |b| b.primary())
                            .when(self.mode != ViewMode::Preview, |b| b.ghost())
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.set_mode(ViewMode::Preview, window, cx)
                            })),
                    ),
            )
    }

    pub(crate) fn save_settings(&mut self, cx: &mut Context<Self>) {
        if !self.persist_settings {
            return;
        }
        if let Err(e) = self.settings.save() {
            log::error!("couldn't save settings: {e}");
            self.set_notice(format!("Couldn't save settings: {e}"), cx);
        }
    }

    fn render_document(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        match self.mode {
            ViewMode::Raw => self.render_raw_editor(window, cx),
            ViewMode::Preview => self.render_preview(cx),
        }
    }

    fn render_status_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let text = self.text(cx);
        let words = word_count(&text);
        let notice = self.notice.clone().unwrap_or_default();
        h_flex()
            .h(px(26.))
            .px_4()
            .gap_4()
            .items_center()
            .border_t_1()
            .border_color(theme.border)
            .text_xs()
            .font_family(theme.mono_font_family.clone())
            .text_color(theme.muted_foreground)
            .child(format!("{words} words"))
            .child(div().flex_1().child(notice))
            .when(self.settings.continuous, |d| {
                d.child(if self.continuous.is_grading() {
                    "Grading with Jev…".to_string()
                } else if self.continuous.is_checking() {
                    "Checking as you write…".to_string()
                } else if self.settings.jev_prefilter {
                    format!(
                        "As you write: on · Jev > {:.0}%",
                        self.settings.jev_threshold * 100.
                    )
                } else {
                    "As you write: on".to_string()
                })
            })
            .children(self.render_update_status(cx))
            .child(self.service_status.label())
    }

    pub(crate) fn render_sidebar_frame(
        &self,
        body: impl IntoElement,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = cx.theme().clone();
        v_flex()
            .size_full()
            .border_l_1()
            .border_color(theme.border)
            .bg(theme.sidebar)
            .child(
                h_flex()
                    .h(px(40.))
                    .px_4()
                    .items_center()
                    .border_b_1()
                    .border_color(theme.border)
                    .text_sm()
                    .font_family(theme.mono_font_family.clone())
                    .text_color(theme.muted_foreground)
                    .child(div().flex_1().child("Assistant"))
                    .child(
                        Button::new("markdown-guide")
                            .label("?")
                            .xsmall()
                            .ghost()
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.on_markdown_guide(&crate::MarkdownGuide, window, cx)
                            })),
                    )
                    .child(
                        Button::new("appearance-panel")
                            .label("Aa")
                            .xsmall()
                            .ghost()
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.on_appearance_and_fonts(&crate::AppearanceAndFonts, window, cx)
                            })),
                    ),
            )
            .child(div().flex_1().min_h_0().child(body))
    }
}

impl Focusable for Workspace {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let sidebar_body = self.render_sidebar_body(cx);
        let (background, foreground) = (cx.theme().background, cx.theme().foreground);
        v_flex()
            .id("workspace")
            .key_context("Workspace")
            .track_focus(&self.focus_handle)
            .capture_action(cx.listener(Self::on_paste_capture))
            .on_action(cx.listener(Self::on_new))
            .on_action(cx.listener(Self::on_open))
            .on_action(cx.listener(Self::on_open_folder))
            .on_action(cx.listener(Self::on_toggle_files))
            .on_action(cx.listener(Self::on_follow_link))
            .on_action(cx.listener(Self::on_go_back))
            .on_action(cx.listener(Self::on_save))
            .on_action(cx.listener(Self::on_save_as))
            .on_action(cx.listener(Self::on_toggle_preview))
            .on_action(cx.listener(Self::on_toggle_ruler))
            .on_action(cx.listener(Self::on_toggle_outline))
            .on_action(cx.listener(Self::on_reflow))
            .on_action(cx.listener(Self::on_bold))
            .on_action(cx.listener(Self::on_italic))
            .on_action(cx.listener(Self::on_strikethrough))
            .on_action(cx.listener(Self::on_inline_code))
            .on_action(cx.listener(Self::on_insert_link))
            .on_action(cx.listener(Self::on_heading1))
            .on_action(cx.listener(Self::on_heading2))
            .on_action(cx.listener(Self::on_heading3))
            .on_action(cx.listener(Self::on_quote))
            .on_action(cx.listener(Self::on_bulleted_list))
            .on_action(cx.listener(Self::on_numbered_list))
            .on_action(cx.listener(Self::on_code_block))
            .on_action(cx.listener(Self::on_copy_edit))
            .on_action(cx.listener(Self::on_fact_check))
            .on_action(cx.listener(Self::on_find_references))
            .on_action(cx.listener(Self::on_review_document))
            .on_action(cx.listener(Self::on_toggle_continuous))
            .on_action(cx.listener(Self::on_toggle_jev))
            .on_action(cx.listener(Self::on_set_jev_key))
            .on_action(cx.listener(Self::on_model_provider))
            .on_action(cx.listener(Self::on_show_setup))
            .on_action(cx.listener(Self::on_toggle_dark_mode))
            .on_action(cx.listener(Self::on_appearance_and_fonts))
            .on_action(cx.listener(Self::on_increase_font_size))
            .on_action(cx.listener(Self::on_decrease_font_size))
            .on_action(cx.listener(Self::on_reset_font_size))
            .on_action(cx.listener(Self::on_show_log_file))
            .on_action(cx.listener(Self::on_show_crash_reports))
            .on_action(cx.listener(Self::on_report_problem))
            .on_action(cx.listener(Self::on_markdown_guide))
            .on_action(cx.listener(Self::on_toggle_verbose_logging))
            .on_action(cx.listener(Self::on_check_for_updates))
            .on_action(cx.listener(Self::on_restart_to_update))
            .on_action(cx.listener(Self::on_toggle_auto_update))
            .size_full()
            .bg(background)
            .text_color(foreground)
            .child({
                // Initial sizes only; after that the split keeps what the
                // user dragged it to.
                let width = f32::from(window.viewport_size().width);
                let fraction = self.settings.assistant_fraction;
                div().flex_1().min_h_0().child(
                    h_resizable("split")
                        .with_state(&self.split)
                        .child(
                            resizable_panel()
                                .size(px(width * (1. - fraction)))
                                .size_range(px(EDITOR_MIN)..Pixels::MAX)
                                .child(
                                    h_flex().size_full().children(self.render_files(cx)).child(
                                        v_flex()
                                            .flex_1()
                                            .min_w_0()
                                            .h_full()
                                            .child(self.render_toolbar(cx))
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_h_0()
                                                    .child(self.render_document(window, cx)),
                                            ),
                                    ),
                                ),
                        )
                        .child(
                            resizable_panel()
                                .size(px(width * fraction))
                                .size_range(px(SIDEBAR_MIN)..Pixels::MAX)
                                .child(self.render_sidebar_frame(sidebar_body, cx)),
                        ),
                )
            })
            .child(self.render_status_bar(cx))
    }
}

/// The line `offset` is on, without its line break.
fn line_at(text: &str, offset: usize) -> std::ops::Range<usize> {
    let offset = offset.min(text.len());
    let start = text[..offset].rfind('\n').map_or(0, |i| i + 1);
    let end = text[offset..].find('\n').map_or(text.len(), |i| offset + i);
    start..end
}

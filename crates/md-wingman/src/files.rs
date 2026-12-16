//! The project in the window: the Files pane beside the editor, going from
//! file to file by a click or a link, and the menu that offers files and
//! sections while a link is being written.
//!
//! The folder is read off the UI thread. Nothing here opens a dialog or
//! moves the cursor unless the writer asked for it: suggestions are a menu
//! at the caret that typing goes straight through.

use std::cell::RefCell;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::str::FromStr as _;
use std::sync::Arc;

use gpui_kit::component::input::{
    CompletionProvider, DefinitionProvider, EditorState, Input, InputEvent, InputState, Rope,
    RopeExt as _,
};
use gpui_kit::component::{ActiveTheme as _, Sizable as _, Theme, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use lsp_types::{
    CompletionContext, CompletionItem, CompletionItemKind, CompletionResponse, CompletionTextEdit,
    LocationLink, TextEdit, Uri,
};

use crate::links::{self, Dest, Link};
use crate::project::{self, Broken, Index, Row, Suggestion};
use crate::workspace::{ViewMode, Workspace};
use crate::{FollowLink, GoBack, OpenFolder, ToggleFiles};

/// The Files pane's width, and how far each folder's files are drawn in.
const PANE_WIDTH: f32 = 240.;
const PANE_INDENT: f32 = 12.;
/// Room for a file's title beside what the suggestion says.
const MENU_WIDTH: f32 = 480.;
/// How a link to follow is handed from the editor back to the workspace.
const FOLLOW: &str = "md-wingman:follow?";

/// What the editor's providers know of the project. They are asked in the
/// middle of the editor's own work, when the workspace can't be read.
#[derive(Default)]
struct Shared {
    index: Arc<Index>,
    /// The open document's path in the project.
    doc: Option<PathBuf>,
}

pub struct Project {
    pub(crate) root: Option<PathBuf>,
    pub(crate) index: Arc<Index>,
    /// The folder is being read for the first time.
    reading: bool,
    /// Counts the reads, so only the latest one's result is kept.
    reads: u64,
    filter: Entity<InputState>,
    shared: Rc<RefCell<Shared>>,
    /// The open document's links that lead nowhere.
    pub(crate) broken: Vec<Broken>,
    /// The files left by following a link or a click, to go back to.
    history: Vec<PathBuf>,
    _subscriptions: Vec<Subscription>,
}

impl Project {
    pub fn new(
        editor: &Entity<EditorState>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Self {
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder("Filter files"));
        let shared: Rc<RefCell<Shared>> = Rc::default();
        let workspace = cx.weak_entity();
        editor.update(cx, |state, _| {
            let lsp = state.lsp_mut();
            lsp.completion_provider = Some(Rc::new(LinkSuggestions(shared.clone())));
            lsp.completion_menu.max_width = px(MENU_WIDTH);
            // The menu's own marking assumes labels start as typed.
            lsp.set_completion_highlighter(Rc::new(|_, _| Vec::new()));
            lsp.definition_provider = Some(Rc::new(LinkTargets));
            lsp.show_document = Some(Rc::new(move |params, window, cx| {
                let Some(dest) = params.uri.as_str().strip_prefix(FOLLOW) else {
                    // The web: the editor opens it in the browser.
                    return false;
                };
                let dest = links::decode(dest);
                let workspace = workspace.clone();
                // The editor is in the middle of handling the click.
                window.defer(cx, move |window, cx| {
                    let _ = workspace.update(cx, |ws, cx| ws.follow_link(&dest, window, cx));
                });
                true
            }));
        });
        let subscriptions = vec![
            cx.subscribe(&filter, |_, _, event: &InputEvent, cx| {
                if let InputEvent::Change = event {
                    cx.notify();
                }
            }),
            // Files may have changed while another app was in front.
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    this.read_project(cx);
                }
            }),
        ];
        Project {
            root: None,
            index: Arc::default(),
            reading: false,
            reads: 0,
            filter,
            shared,
            broken: Vec::new(),
            history: Vec::new(),
            _subscriptions: subscriptions,
        }
    }
}

/// Offers files and sections while a link is being written.
struct LinkSuggestions(Rc<RefCell<Shared>>);

impl CompletionProvider for LinkSuggestions {
    fn completions(
        &self,
        text: &Rope,
        offset: usize,
        _: CompletionContext,
        _: &mut Window,
        _: &mut App,
    ) -> Task<Result<CompletionResponse>> {
        let document = text.to_string();
        let found = match links::typing(&document, offset) {
            Some(typing) => {
                let headings = links::parse(&document).headings;
                let shared = self.0.borrow();
                project::suggestions(&shared.index, shared.doc.as_deref(), &headings, &typing)
            }
            None => Vec::new(),
        };
        let items = found.into_iter().map(|s| completion_item(text, s));
        Task::ready(Ok(CompletionResponse::Array(items.collect())))
    }

    /// Asked on every keystroke; `completions` is what knows whether a
    /// link is being written, and offers nothing when none is.
    fn is_completion_trigger(&self, _: usize, new_text: &str, _: &mut App) -> bool {
        !new_text.contains('\n')
    }
}

fn completion_item(text: &Rope, suggestion: Suggestion) -> CompletionItem {
    let range = lsp_types::Range::new(
        text.offset_to_position(suggestion.range.start),
        text.offset_to_position(suggestion.range.end),
    );
    CompletionItem {
        label: suggestion.label,
        detail: Some(suggestion.detail),
        kind: Some(if suggestion.section {
            CompletionItemKind::REFERENCE
        } else {
            CompletionItemKind::FILE
        }),
        text_edit: Some(CompletionTextEdit::Edit(TextEdit {
            range,
            new_text: suggestion.text,
        })),
        ..Default::default()
    }
}

/// Makes a link in the editor a place to go: ⌘-click follows it.
struct LinkTargets;

impl DefinitionProvider for LinkTargets {
    fn definitions(
        &self,
        text: &Rope,
        offset: usize,
        _: &mut Window,
        _: &mut App,
    ) -> Task<Result<Vec<LocationLink>>> {
        let link = links::link_at(&text.to_string(), offset);
        let location = link.and_then(|link| location_of(text, &link));
        Task::ready(Ok(location.into_iter().collect()))
    }
}

fn location_of(text: &Rope, link: &Link) -> Option<LocationLink> {
    let uri = match links::dest(&link.dest) {
        Dest::Web => Uri::from_str(link.dest.trim()).ok()?,
        _ => Uri::from_str(&format!("{FOLLOW}{}", encode_all(&link.dest))).ok()?,
    };
    let origin = lsp_types::Range::new(
        text.offset_to_position(link.range.start),
        text.offset_to_position(link.range.end),
    );
    Some(LocationLink {
        origin_selection_range: Some(origin),
        target_uri: uri,
        target_range: Default::default(),
        target_selection_range: Default::default(),
    })
}

/// Escapes everything but letters and digits, so any link fits in a URI.
fn encode_all(text: &str) -> String {
    let escape = |byte: u8| match byte {
        b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' => (byte as char).to_string(),
        other => format!("%{other:02X}"),
    };
    text.bytes().map(escape).collect()
}

impl Workspace {
    /// Opens `root` as the project and reads it in the background. The
    /// document that is open stays open.
    pub(crate) fn open_project(&mut self, root: PathBuf, cx: &mut Context<Self>) {
        log::info!("opening the folder {}", root.display());
        self.project.root = Some(root.clone());
        self.project.index = Arc::default();
        self.project.reading = true;
        self.project.history.clear();
        self.settings.project = Some(root);
        self.settings.show_files = true;
        self.save_settings(cx);
        self.links_changed(cx);
        self.read_project(cx);
        cx.notify();
    }

    /// Opens the project the settings remember, at launch, if its folder
    /// is still there.
    pub(crate) fn restore_project(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.settings.project.clone().filter(|root| root.is_dir()) else {
            return;
        };
        self.project.root = Some(root);
        self.project.reading = true;
        self.read_project(cx);
    }

    /// Reads the project's folder again, off the UI thread.
    pub(crate) fn read_project(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self.project.root.clone() else {
            return;
        };
        self.project.reads += 1;
        let read = self.project.reads;
        let previous = self.project.index.clone();
        let started = std::time::Instant::now();
        let scan = cx.background_executor().spawn({
            let root = root.clone();
            async move { project::scan(&root, &previous) }
        });
        cx.spawn(async move |this, cx| {
            let index = scan.await;
            let _ = this.update(cx, |this, cx| {
                if this.project.reads != read || this.project.root.as_ref() != Some(&root) {
                    return;
                }
                log::debug!(
                    "read {} Markdown files in {} in {:?}",
                    index.files.len(),
                    root.display(),
                    started.elapsed()
                );
                this.project.reading = false;
                if *this.project.index != index {
                    this.project.index = Arc::new(index);
                    this.links_changed(cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The open document's path in the project, when it is in it.
    pub(crate) fn document_in_project(&self) -> Option<PathBuf> {
        let root = self.project.root.as_ref()?;
        let path = self.document_path()?;
        path.strip_prefix(root).ok().map(PathBuf::from)
    }

    /// The document, or what is known of the project, changed: tell the
    /// suggestions, and look again for links that lead nowhere.
    pub(crate) fn links_changed(&mut self, cx: &mut Context<Self>) {
        let doc = self.document_in_project();
        let parsed = links::parse(&self.text(cx));
        self.project.broken = project::broken_links(
            &self.project.index,
            doc.as_deref(),
            &parsed.headings,
            &parsed.links,
        );
        let mut shared = self.project.shared.borrow_mut();
        shared.index = self.project.index.clone();
        shared.doc = doc;
    }

    pub(crate) fn on_open_folder(
        &mut self,
        _: &OpenFolder,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Open Folder".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(mut paths))) = paths.await else {
                return;
            };
            let Some(path) = paths.pop() else { return };
            let _ = this.update(cx, |this, cx| this.open_project(path, cx));
        })
        .detach();
    }

    /// Shows or hides the Files pane. With no folder open yet, asks for
    /// one.
    pub(crate) fn on_toggle_files(
        &mut self,
        _: &ToggleFiles,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.project.root.is_none() {
            self.on_open_folder(&OpenFolder, window, cx);
            return;
        }
        self.settings.show_files = !self.settings.show_files;
        self.save_settings(cx);
        cx.notify();
    }

    /// Opens another file in place of the document, and goes to `section`
    /// of it. The document has to be saved first: nothing is thrown away
    /// or written without being asked.
    pub(crate) fn go_to_file(
        &mut self,
        path: PathBuf,
        section: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let current = self.document_path();
        if current.as_deref() != Some(path.as_path()) {
            if self.is_dirty() {
                self.set_notice("Save your changes before opening another file", cx);
                return false;
            }
            if !path.is_file() {
                self.set_notice(format!("There's no file at {}", path.display()), cx);
                return false;
            }
            self.open_path(path.clone(), window, cx);
            if self.document_path().as_deref() != Some(path.as_path()) {
                return false;
            }
            self.project.history.extend(current);
        }
        if let Some(section) = section {
            self.go_to_section(section, window, cx);
        }
        true
    }

    /// Goes to the heading a link names with `#section`.
    pub(crate) fn go_to_section(
        &mut self,
        section: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let headings = links::parse(&self.text(cx)).headings;
        let Some(heading) = headings.iter().find(|h| h.slug == section) else {
            if !section.is_empty() {
                self.set_notice(format!("There's no section #{section} here"), cx);
            }
            return;
        };
        self.show_range(heading.range.clone(), window, cx);
    }

    /// Brings a range of the document into view: selected in the editor,
    /// lit for a moment in the preview.
    fn show_range(&mut self, range: Range<usize>, window: &mut Window, cx: &mut Context<Self>) {
        match self.mode {
            ViewMode::Preview => self.show_in_preview(range, cx),
            ViewMode::Raw => self.editor().update(cx, |state, cx| {
                state.set_selected_range(range, cx);
                state.focus(window, cx);
            }),
        }
    }

    /// Goes where a link leads: a section here, another file, or the web.
    pub(crate) fn follow_link(&mut self, link: &str, window: &mut Window, cx: &mut Context<Self>) {
        let (path, section) = match links::dest(link) {
            Dest::Web => {
                cx.open_url(link.trim());
                return;
            }
            Dest::Section(section) => {
                self.go_to_section(&section, window, cx);
                return;
            }
            Dest::File { path, section } => (path, section),
        };
        let document = self.document_path();
        let dir = document.as_deref().and_then(Path::parent);
        let Some(dir) = dir.or(self.project.root.as_deref()) else {
            self.set_notice(
                "Save this document to follow links from it to other files",
                cx,
            );
            return;
        };
        let target = links::resolve(self.project.root.as_deref(), dir, &path);
        if project::is_markdown(&target) {
            self.go_to_file(target, section.as_deref(), window, cx);
        } else if target.exists() {
            // A picture or a PDF: whatever opens it on this Mac.
            cx.open_with_system(&target);
        } else {
            self.set_notice(format!("There's no file at {}", target.display()), cx);
        }
    }

    /// Follows the link the cursor is in.
    pub(crate) fn on_follow_link(
        &mut self,
        _: &FollowLink,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.mode != ViewMode::Raw {
            return;
        }
        let cursor = self.editor().read(cx).selected_range().start;
        match links::link_at(&self.text(cx), cursor) {
            Some(link) => self.follow_link(&link.dest, window, cx),
            None => self.set_notice("Put the cursor in a link to follow it", cx),
        }
    }

    /// Goes back to the file a link or a click led away from.
    pub(crate) fn on_go_back(&mut self, _: &GoBack, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.project.history.pop() else {
            return;
        };
        if self.go_to_file(path.clone(), None, window, cx) {
            // Going back isn't itself somewhere to go back from.
            self.project.history.pop();
        } else {
            self.project.history.push(path);
        }
    }

    /// The files the pane lists, for tests.
    #[cfg(test)]
    pub(crate) fn listed_files(&self, cx: &App) -> Vec<String> {
        let filter = self.project.filter.read(cx).value().to_string();
        let rows = project::rows(&self.project.index, &filter);
        let name = |row: &Row| match row {
            Row::Folder { name, .. } => format!("{name}/"),
            Row::File { index, .. } => self.project.index.files[*index].file_name(),
        };
        rows.iter().map(name).collect()
    }

    /// Sets the pane's filter, for tests.
    #[cfg(test)]
    pub(crate) fn filter_files(
        &mut self,
        filter: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let filter = filter.to_string();
        self.project
            .filter
            .update(cx, |state, cx| state.set_value(filter, window, cx));
    }

    /// The Files pane, when a folder is open and the pane isn't hidden.
    pub(crate) fn render_files(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let root = self.project.root.as_ref()?;
        if !self.settings.show_files {
            return None;
        }
        let theme = cx.theme().clone();
        let index = &self.project.index;
        let filter = self.project.filter.read(cx).value().to_string();
        let rows = project::rows(index, &filter);
        let doc = self.document_in_project();
        let folder = root.file_name().unwrap_or(root.as_os_str());
        let note = |text: &str| {
            div()
                .px_3()
                .py_1()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(SharedString::from(text.to_string()))
        };
        let empty = match (
            rows.is_empty(),
            self.project.reading,
            index.files.is_empty(),
        ) {
            (false, ..) => None,
            (true, true, _) => Some("Reading the folder…"),
            (true, false, true) => Some("No Markdown files here yet."),
            (true, false, false) => Some("No file matches."),
        };
        let files = rows
            .iter()
            .map(|row| self.render_file_row(row, doc.as_deref(), &theme, cx));
        let list = v_flex()
            .id("files-list")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .children(files)
            .children(empty.map(&note))
            .when(index.truncated, |list| {
                list.child(note("There are more files than are listed here."))
            });
        let pane = v_flex()
            .id("files-pane")
            .test_support()
            .flex_none()
            .w(px(PANE_WIDTH))
            .h_full()
            .border_r_1()
            .border_color(theme.border)
            .bg(theme.sidebar)
            .child(
                h_flex()
                    .h(px(40.))
                    .flex_none()
                    .px_3()
                    .items_center()
                    .border_b_1()
                    .border_color(theme.border)
                    .text_sm()
                    .font_family(theme.mono_font_family.clone())
                    .text_color(theme.muted_foreground)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(SharedString::from(folder.to_string_lossy().into_owned())),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .p_2()
                    .child(Input::new(&self.project.filter).small().cleanable(true)),
            )
            .child(list)
            .children(self.render_link_notes(doc.as_deref(), &theme, cx));
        Some(pane.into_any_element())
    }

    fn render_file_row(
        &self,
        row: &Row,
        doc: Option<&Path>,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let indent = |depth: usize| px(PANE_INDENT * (depth as f32 + 1.));
        let (index, depth) = match row {
            Row::Folder { name, depth } => {
                return div()
                    .pl(indent(*depth))
                    .pr_2()
                    .py_0p5()
                    .truncate()
                    .text_xs()
                    .font_family(theme.mono_font_family.clone())
                    .text_color(theme.muted_foreground)
                    .child(SharedString::from(format!("{name}/")))
                    .into_any_element();
            }
            Row::File { index, depth } => (*index, *depth),
        };
        let file = &self.project.index.files[index];
        let open = Some(file.rel.as_path()) == doc;
        let rel = file.rel.clone();
        h_flex()
            .id(ElementId::Name(
                format!("file-{}", file.shown_path()).into(),
            ))
            .test_support()
            .w_full()
            .pl(indent(depth))
            .pr_2()
            .py_0p5()
            .cursor_pointer()
            .text_sm()
            .when(open, |row| {
                row.bg(theme.muted).font_weight(FontWeight::MEDIUM)
            })
            .hover(|style| style.bg(theme.muted))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(SharedString::from(file.file_name())),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                let Some(root) = this.project.root.clone() else {
                    return;
                };
                this.go_to_file(root.join(&rel), None, window, cx);
            }))
            .into_any_element()
    }

    /// Under the files: what links to the open document, and which of its
    /// own links lead nowhere.
    fn render_link_notes(
        &self,
        doc: Option<&Path>,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let index = &self.project.index;
        let backlinks = doc.map(|doc| index.backlinks(doc)).unwrap_or_default();
        if backlinks.is_empty() && self.project.broken.is_empty() {
            return None;
        }
        let heading = |text: &str| {
            div()
                .px_3()
                .pt_2()
                .pb_1()
                .text_xs()
                .font_family(theme.mono_font_family.clone())
                .text_color(theme.muted_foreground)
                .child(SharedString::from(text.to_string()))
        };
        let row = |id: String, text: String| {
            div()
                .id(ElementId::Name(id.into()))
                .test_support()
                .px_3()
                .py_0p5()
                .truncate()
                .text_xs()
                .cursor_pointer()
                .hover(|style| style.bg(theme.muted))
                .child(SharedString::from(text))
        };
        let from = backlinks.iter().map(|(file, link)| {
            let (rel, range) = (file.rel.clone(), link.range.clone());
            row(
                format!("linked-from-{}", file.shown_path()),
                file.shown_path(),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                this.go_to_link_in(&rel, range.clone(), window, cx)
            }))
        });
        let broken = self.project.broken.iter().enumerate().map(|(at, broken)| {
            let range = broken.link.range.clone();
            let text = format!("{} · {}", broken.link.dest, broken.why);
            row(format!("broken-link-{at}"), text)
                .text_color(theme.danger)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.show_range(range.clone(), window, cx)
                }))
        });
        let notes = v_flex()
            .id("link-notes")
            .flex_none()
            .max_h(px(280.))
            .overflow_y_scroll()
            .pb_2()
            .border_t_1()
            .border_color(theme.border)
            .when(!backlinks.is_empty(), |notes| {
                notes.child(heading("Linked from")).children(from)
            })
            .when(!self.project.broken.is_empty(), |notes| {
                notes
                    .child(heading("Links that lead nowhere"))
                    .children(broken)
            });
        Some(notes.into_any_element())
    }

    /// Opens a file of the project where it makes a link.
    fn go_to_link_in(
        &mut self,
        rel: &Path,
        link: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(root) = self.project.root.clone() else {
            return;
        };
        if self.go_to_file(root.join(rel), None, window, cx) {
            self.show_range(link, window, cx);
        }
    }
}

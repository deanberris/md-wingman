//! The preview: the document rendered as it will read.
//!
//! One Markdown view lives as long as the window and is given the document's
//! text whenever it changes, so places in it (a footnote, a block, a
//! finding's quote) can be addressed by where they are in the source, and
//! scrolled to.

use std::cell::Cell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::component::text::{
    MarkdownExtensions, RangeHighlight, RenderedText, TextView, TextViewState,
};
use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::document::split_front_matter;
use crate::footnotes::{self, FootnotePlugin, Mark, ReferencePlugin};
use crate::outline::{self, Entry, Kind};
use crate::workspace::{ViewMode, Workspace};

/// Comfortable line length for reading the preview.
const PREVIEW_MAX_WIDTH: f32 = 720.;

/// Where a place scrolled to ends up in the pane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    /// Scroll just far enough to see it.
    Nearest,
    /// Put it near the top, as following a link does.
    Top,
}

/// The gap left above a place scrolled to the top.
const TOP_GAP: f32 = 24.;
/// How long a selection still counts after a click elsewhere cleared it.
const SELECTION_GRACE: Duration = Duration::from_millis(400);
/// How long the place gone to stays lit, so the eye finds it even when
/// nothing had to scroll.
const FLASH: Duration = Duration::from_millis(1200);
/// The navigation pane's width, and how far each level is drawn in.
const OUTLINE_WIDTH: f32 = 240.;
const OUTLINE_INDENT: f32 = 12.;

pub struct Preview {
    state: Entity<TextViewState>,
    /// Scrolls the pane the view sits in.
    scroll: ScrollHandle,
    /// Where the body the view renders starts in the document: after the
    /// front matter, which is drawn apart from it.
    body_start: usize,
    /// A place in the document to scroll to once the view has parsed the
    /// text it is in.
    pending_reveal: Option<Range<usize>>,
    /// How the scroll under way lines its place up.
    align: Rc<Cell<Align>>,
    /// The footnote references and footnotes in the body, by where they
    /// are in it.
    footnotes: Vec<Mark>,
    /// Every block in the body, for the navigation pane.
    outline: Vec<Entry>,
    /// A view for each footnote's text, by its label. The main view can't
    /// scroll to a block a plugin draws, but a view inside one can be
    /// scrolled to.
    footnote_views: HashMap<String, Entity<TextViewState>>,
    /// The place just gone to, lit for a moment, as a range of the
    /// document.
    flash: Option<Range<usize>>,
    /// Counts the places gone to, so only the latest one's flash is
    /// cleared when its time is up.
    flashes: usize,
    /// What is painted in the view now, and the rendering it was painted
    /// on, to paint again only when either changes.
    painted: Vec<(Range<usize>, Hsla)>,
    painted_on: Option<RenderedText>,
    /// The last selection seen in the view, and when it went away. A click
    /// on a button outside the text clears the view's selection before the
    /// button hears of it, so the selection counts for a moment longer.
    selection: Option<(Range<usize>, Option<Instant>)>,
    _observe_self: Subscription,
    _observe: Subscription,
}

impl Preview {
    pub fn new(cx: &mut Context<Workspace>) -> Self {
        let state = cx.new(|cx| TextViewState::markdown("", cx).selectable(true));
        // A parse landing announces itself here, so a scroll that was
        // waiting for it can go ahead.
        let observe = cx.observe(&state, |this, _, cx| {
            this.flush_preview_reveal(cx);
            this.refresh_preview_highlights(cx);
            this.preview_selection_changed(cx);
        });
        Preview {
            state,
            scroll: ScrollHandle::new(),
            body_start: 0,
            pending_reveal: None,
            align: Rc::new(Cell::new(Align::Nearest)),
            footnotes: Vec::new(),
            outline: Vec::new(),
            footnote_views: HashMap::new(),
            flash: None,
            flashes: 0,
            painted: Vec::new(),
            painted_on: None,
            selection: None,
            // Findings come, go and move with the workspace's own changes.
            _observe_self: cx.observe_self(|this, cx| this.refresh_preview_highlights(cx)),
            _observe: observe,
        }
    }

    /// The preview's rendered text, when it is of `body`. Just after an
    /// edit it may still be of the text before it.
    fn rendered(&self, body: &str, cx: &App) -> Option<RenderedText> {
        let rendered = self.state.read(cx).rendered_text();
        (rendered.source() == body).then_some(rendered)
    }

    /// How many places cite the footnote labelled `label`.
    pub(crate) fn citation_count(&self, label: &str) -> usize {
        footnotes::citations(&self.footnotes, label).count()
    }

    /// Whether the footnote labelled `label` is the first in the document.
    pub(crate) fn is_first_footnote(&self, label: &str) -> bool {
        let mut footnotes = self.outline.iter().filter_map(|entry| match &entry.kind {
            Kind::Footnote(label) => Some(label.as_str()),
            _ => None,
        });
        footnotes.next() == Some(label)
    }

    /// Which of the citations of `label` starts at `start` in the body.
    pub(crate) fn citation_index(&self, label: &str, start: usize) -> usize {
        footnotes::citations(&self.footnotes, label)
            .position(|range| range.start == start)
            .unwrap_or(0)
    }
}

impl Workspace {
    /// Gives the preview the document's text as it is now. Cheap when
    /// nothing changed.
    pub(crate) fn sync_preview(&mut self, cx: &mut Context<Self>) {
        let text = self.text(cx);
        let (_, body) = split_front_matter(&text);
        self.preview.body_start = text.len() - body.len();
        if self.preview.state.read(cx).rendered_text().source() != body {
            // Ranges of the old text mean nothing in the new.
            self.preview.selection = None;
        }
        self.preview.footnotes = footnotes::marks(body);
        self.preview.outline = outline::outline(body);
        self.sync_footnote_views(body, cx);
        self.preview
            .state
            .update(cx, |state, cx| state.set_text(body, cx));
    }

    /// Where a range of the document (in bytes of its Markdown) is in the
    /// preview's rendered text. `None` when nothing of it is rendered, such
    /// as front matter or a heading's `#`, or when the preview hasn't parsed
    /// the current text yet.
    pub(crate) fn preview_range(&self, source: Range<usize>, cx: &App) -> Option<Range<usize>> {
        let text = self.text(cx);
        let start = self.preview.body_start;
        let body = text.get(start..)?;
        let source = source.start.checked_sub(start)?..source.end.checked_sub(start)?;
        self.preview.rendered(body, cx)?.range_for_source(source)
    }

    /// Scrolls the preview to a range of the document, when the preview is
    /// showing. If the preview is still parsing an edit, it scrolls once
    /// that lands.
    pub(crate) fn reveal_in_preview(
        &mut self,
        source: Range<usize>,
        align: Align,
        cx: &mut Context<Self>,
    ) {
        if self.mode != ViewMode::Preview {
            return;
        }
        self.preview.align.set(align);
        self.sync_preview(cx);
        if self.starts_the_body(&source, cx) {
            // The first thing in the document: show what's above it too
            // (the front matter and the top margin).
            self.preview.pending_reveal = None;
            self.preview.scroll.set_offset(Point::default());
            cx.notify();
            return;
        }
        self.preview.pending_reveal = Some(source);
        self.flush_preview_reveal(cx);
    }

    /// Whether nothing is rendered above `source`: it is in the front
    /// matter, or on the first line of text after it.
    fn starts_the_body(&self, source: &Range<usize>, cx: &App) -> bool {
        let text = self.text(cx);
        let start = self.preview.body_start;
        let Some(body) = text.get(start..) else {
            return false;
        };
        let first = start + (body.len() - body.trim_start().len());
        source.start <= first
            || text
                .get(first..source.start)
                .is_some_and(|before| !before.contains('\n'))
    }

    /// Keeps one view per footnote, holding what the footnote says.
    fn sync_footnote_views(&mut self, body: &str, cx: &mut Context<Self>) {
        let mut views = std::mem::take(&mut self.preview.footnote_views);
        let mut kept = HashMap::new();
        for entry in &self.preview.outline {
            let Kind::Footnote(label) = &entry.kind else {
                continue;
            };
            let text = footnotes::footnote_body(&body[entry.range.clone()]);
            let view = views
                .remove(label)
                .unwrap_or_else(|| cx.new(|cx| TextViewState::markdown("", cx).selectable(true)));
            view.update(cx, |state, cx| state.set_text(&text, cx));
            kept.insert(label.clone(), view);
        }
        self.preview.footnote_views = kept;
    }

    /// The view of what the footnote labelled `label` says, and the
    /// handler that scrolls the pane to a place in it.
    pub(crate) fn footnote_view(&self, label: &str) -> Option<TextView> {
        let state = self.preview.footnote_views.get(label)?;
        Some(TextView::new(state).on_reveal(self.reveal_handler()))
    }

    /// Scrolls the preview to the footnote labelled `label`.
    pub(crate) fn go_to_footnote(&mut self, label: &str, cx: &mut Context<Self>) {
        if self.mode != ViewMode::Preview {
            return;
        }
        self.sync_preview(cx);
        let Some(view) = self.preview.footnote_views.get(label).cloned() else {
            return;
        };
        self.preview.pending_reveal = None;
        self.preview.align.set(Align::Top);
        let color = cx.theme().selection;
        view.update(cx, |state, cx| {
            // Its first line, once the view has parsed it, and all of it
            // lit for a moment.
            let rendered = state.rendered_text();
            let text = rendered.as_str();
            let end = text.chars().next().map_or(0, char::len_utf8);
            if let Err(e) = state.reveal_range(0..end, cx) {
                log::warn!("couldn't scroll the preview to a footnote: {e:?}");
            }
            let all = 0..text.trim_end().len();
            if !all.is_empty() {
                let _ = state.set_range_highlights([RangeHighlight::new(all, color)], cx);
            }
        });
        cx.spawn(async move |_, cx| {
            cx.background_executor().timer(FLASH).await;
            view.update(cx, |state, cx| state.clear_range_highlights(cx));
        })
        .detach();
    }

    /// Scrolls the preview to the `nth` place that cites the footnote
    /// labelled `label`.
    pub(crate) fn go_to_citation(&mut self, label: &str, nth: usize, cx: &mut Context<Self>) {
        let Some(range) = footnotes::citations(&self.preview.footnotes, label).nth(nth) else {
            return;
        };
        let start = self.preview.body_start;
        let range = start + range.start..start + range.end;
        self.show_in_preview(range, cx);
    }

    /// Scrolls the preview to a range of the document and lights it for a
    /// moment.
    pub(crate) fn show_in_preview(&mut self, source: Range<usize>, cx: &mut Context<Self>) {
        self.reveal_in_preview(source.clone(), Align::Top, cx);
        self.flash_in_preview(source, cx);
    }

    /// Lights a range of the document in the preview for a moment.
    fn flash_in_preview(&mut self, source: Range<usize>, cx: &mut Context<Self>) {
        self.preview.flash = Some(source);
        self.preview.flashes += 1;
        let flash = self.preview.flashes;
        self.refresh_preview_highlights(cx);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(FLASH).await;
            let _ = this.update(cx, |this, cx| {
                if this.preview.flashes == flash {
                    this.preview.flash = None;
                    this.refresh_preview_highlights(cx);
                }
            });
        })
        .detach();
    }

    /// Paints the findings whose words are in the document, as the editor
    /// does, and the place just gone to.
    pub(crate) fn refresh_preview_highlights(&mut self, cx: &mut Context<Self>) {
        if self.mode != ViewMode::Preview {
            return;
        }
        let text = self.text(cx);
        let Some(body) = text.get(self.preview.body_start..) else {
            return;
        };
        let Some(rendered) = self.preview.rendered(body, cx) else {
            // Still parsing an edit: the view's next change paints.
            return;
        };
        let mut wanted = Vec::new();
        for finding in self.findings.iter().filter(|f| f.visible()) {
            let Some(color) = finding.preview_color() else {
                continue;
            };
            let range = self.finding_range(finding.id, cx);
            if let Some(range) = range.and_then(|range| self.preview_range(range, cx)) {
                wanted.push((range, color));
            }
        }
        // Last, so it shows over a finding it lands on.
        let flash = self.preview.flash.clone();
        if let Some(range) = flash.and_then(|range| self.preview_range(range, cx)) {
            wanted.push((range, cx.theme().selection));
        }
        if self.preview.painted == wanted && self.preview.painted_on.as_ref() == Some(&rendered) {
            return;
        }
        let highlights = wanted
            .iter()
            .map(|(range, color)| RangeHighlight::new(range.clone(), *color));
        let painted = self.preview.state.update(cx, |state, cx| {
            state.set_range_highlights(highlights.collect::<Vec<_>>(), cx)
        });
        if let Err(e) = painted {
            log::warn!("couldn't paint the preview's highlights: {e:?}");
            return;
        }
        self.preview.painted = wanted;
        self.preview.painted_on = Some(rendered);
    }

    /// What is selected in the preview, as a range of the document.
    pub(crate) fn preview_selection(&self, cx: &App) -> Option<Range<usize>> {
        let (selected, gone) = self.preview.selection.clone()?;
        let now = cx.background_executor().now();
        if gone.is_some_and(|gone| now.duration_since(gone) > SELECTION_GRACE) {
            return None;
        }
        let start = self.preview.body_start;
        Some(start + selected.start..start + selected.end)
    }

    /// Keeps up with the view's selection. The fact-checks under it show
    /// in the sidebar, as those under the editor's cursor do.
    fn preview_selection_changed(&mut self, cx: &mut Context<Self>) {
        if self.mode != ViewMode::Preview {
            return;
        }
        let selected = self.preview.state.read(cx).selected_source_range();
        match selected.filter(|range| !range.is_empty()) {
            Some(range) => self.preview.selection = Some((range, None)),
            None => {
                let now = cx.background_executor().now();
                if let Some((_, gone)) = &mut self.preview.selection {
                    gone.get_or_insert(now);
                }
            }
        }
        self.cursor_claims_changed(cx);
    }

    /// Selects everything in the preview, for tests.
    #[cfg(test)]
    pub(crate) fn preview_select_all(&mut self, cx: &mut Context<Self>) {
        self.preview
            .state
            .update(cx, |state, cx| state.select_all(cx));
    }

    /// The words painted in the preview, for tests.
    #[cfg(test)]
    pub(crate) fn preview_painted(&self, cx: &App) -> Vec<String> {
        let rendered = self.preview.state.read(cx).rendered_text();
        let painted = self.preview.painted.iter();
        painted
            .map(|(range, _)| rendered.as_str()[range.clone()].to_string())
            .collect()
    }

    /// Shows or hides the outline beside the preview.
    pub(crate) fn on_toggle_outline(
        &mut self,
        _: &crate::ToggleOutline,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settings.preview_outline = !self.settings.preview_outline;
        self.save_settings(cx);
        cx.notify();
    }

    /// Scrolls the preview to the outline's `index`th block.
    pub(crate) fn go_to_block(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(entry) = self.preview.outline.get(index).cloned() else {
            return;
        };
        if let Kind::Footnote(label) = &entry.kind {
            self.go_to_footnote(label, cx);
            return;
        }
        let start = self.preview.body_start;
        let range = start + entry.range.start..start + entry.range.end;
        self.show_in_preview(range, cx);
    }

    /// The outline's entries as the pane lists them, for tests.
    #[cfg(test)]
    pub(crate) fn outline_labels(&self) -> Vec<String> {
        let entries = self.preview.outline.iter();
        entries
            .map(|e| format!("{} {}", e.kind.glyph(), e.label))
            .collect()
    }

    /// The navigation pane: every block of the document, under its heading.
    fn render_outline(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let entries = self
            .preview
            .outline
            .iter()
            .enumerate()
            .map(|(index, entry)| {
                let heading = matches!(entry.kind, Kind::Heading(_));
                h_flex()
                    .id(ElementId::Name(format!("outline-{index}").into()))
                    .test_support()
                    .w_full()
                    .gap_2()
                    .py_0p5()
                    .pr_2()
                    .pl(px(OUTLINE_INDENT * (f32::from(entry.level) + 1.)))
                    .cursor_pointer()
                    .hover(|style| style.bg(theme.muted))
                    .text_color(if heading {
                        theme.foreground
                    } else {
                        theme.muted_foreground
                    })
                    .when(heading, |row| row.text_sm().font_weight(FontWeight::MEDIUM))
                    .when(!heading, |row| row.text_xs())
                    .child(
                        div()
                            .flex_none()
                            .w(px(16.))
                            .whitespace_nowrap()
                            .font_family(theme.mono_font_family.clone())
                            .text_color(theme.muted_foreground)
                            .child(entry.kind.glyph()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(SharedString::from(entry.label.clone())),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.go_to_block(index, cx)))
            });
        v_flex()
            .id("preview-outline")
            .flex_none()
            .w(px(OUTLINE_WIDTH))
            .h_full()
            .py_3()
            .overflow_y_scroll()
            .border_r_1()
            .border_color(theme.border)
            .children(entries)
            .into_any_element()
    }

    fn flush_preview_reveal(&mut self, cx: &mut Context<Self>) {
        let Some(source) = self.preview.pending_reveal.clone() else {
            return;
        };
        let text = self.text(cx);
        let Some(body) = text.get(self.preview.body_start..) else {
            return;
        };
        if self.preview.rendered(body, cx).is_none() {
            // Still parsing: the view's next change tries again.
            return;
        }
        self.preview.pending_reveal = None;
        let Some(range) = self.preview_range(source, cx) else {
            return;
        };
        self.preview.state.update(cx, |state, cx| {
            if let Err(e) = state.reveal_range(range, cx) {
                log::warn!("couldn't scroll the preview: {e:?}");
            }
        });
    }

    /// How far down the preview is scrolled, for tests.
    #[cfg(test)]
    pub(crate) fn preview_scrolled(&self) -> Pixels {
        -self.preview.scroll.offset().y
    }

    /// The preview's text as rendered, for tests.
    #[cfg(test)]
    pub(crate) fn preview_text(&self, cx: &App) -> String {
        let rendered = self.preview.state.read(cx).rendered_text();
        rendered.as_str().to_string()
    }

    /// Brings a line the view wants seen into the pane, which is a plain
    /// scrolling div and so doesn't follow the view's own scroll requests.
    fn reveal_handler(&self) -> impl Fn(Bounds<Pixels>, &mut Window, &mut App) + 'static {
        let scroll = self.preview.scroll.clone();
        let align = self.preview.align.clone();
        move |line, _, _| {
            let viewport = scroll.bounds();
            let mut offset = scroll.offset();
            let top = viewport.top() + px(TOP_GAP);
            if align.get() == Align::Top {
                offset.y += top - line.top();
            } else if line.top() < viewport.top() {
                offset.y += viewport.top() - line.top();
            } else if line.bottom() > viewport.bottom() {
                offset.y -= line.bottom() - viewport.bottom();
            }
            // No further than the pane scrolls.
            offset.y = offset.y.clamp(-scroll.max_offset().y, px(0.));
            scroll.set_offset(offset);
        }
    }

    pub(crate) fn render_preview(&self, cx: &mut Context<Self>) -> AnyElement {
        let text = self.text(cx);
        let (front_matter, _) = split_front_matter(&text);
        let front_matter = front_matter
            .filter(|f| !f.trim().is_empty())
            .map(|f| render_front_matter(f, cx));
        let extensions = MarkdownExtensions::default()
            .plugin(ReferencePlugin(cx.weak_entity()))
            .plugin(FootnotePlugin(cx.weak_entity()));
        let view = TextView::new(&self.preview.state)
            .markdown_extensions(extensions)
            .on_reveal(self.reveal_handler());
        let outline = (self.settings.preview_outline && !self.preview.outline.is_empty())
            .then(|| self.render_outline(cx));
        let document = div()
            .id("preview-scroll")
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_y_scroll()
            .track_scroll(&self.preview.scroll)
            .child(
                h_flex().w_full().justify_center().child(
                    div()
                        .w_full()
                        .max_w(px(PREVIEW_MAX_WIDTH))
                        .px_8()
                        .py_8()
                        .when_some(self.settings.preview_font.clone(), |d, font| {
                            d.font_family(font)
                        })
                        .children(front_matter)
                        .child(view),
                ),
            );
        h_flex()
            .size_full()
            .children(outline)
            .child(document)
            .into_any_element()
    }
}

/// Front matter in the preview: a small, muted block of its lines, so the
/// post's metadata is visible without reading as part of the post.
fn render_front_matter(front_matter: &str, cx: &App) -> AnyElement {
    let theme = cx.theme();
    v_flex()
        .id("preview-front-matter")
        .test_support()
        .mb_6()
        .px_3()
        .py_2()
        .rounded_md()
        .bg(theme.muted)
        .text_xs()
        .text_color(theme.muted_foreground)
        .font_family(theme.mono_font_family.clone())
        .children(
            front_matter
                .lines()
                .map(|line| div().child(SharedString::from(line.to_string()))),
        )
        .into_any_element()
}

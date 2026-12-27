use futures::Stream as _;
use std::{pin::Pin, task::Poll};

use gpui::{
    App, AppContext as _, Bounds, Context, FocusHandle, IntoElement, KeyBinding, ListState,
    ParentElement as _, Pixels, Point, Render, SharedString, Styled as _, Task, Window,
    prelude::FluentBuilder as _, px,
};

use crate::{
    ActiveTheme, ElementExt,
    async_util::{Receiver, Sender, unbounded},
    highlighter::HighlightTheme,
    input::{self, SelectAll},
    scroll::AutoScroll,
    text::{
        CodeBlockActionsFn, TextViewStyle,
        document::ParsedDocument,
        format,
        node::{self, LinkDefinition, NodeContext},
    },
    v_flex,
};

const CONTEXT: &'static str = "TextView";
pub(crate) fn init(cx: &mut App) {
    cx.bind_keys(vec![
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-c", input::Copy, Some(CONTEXT)),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("ctrl-c", input::Copy, Some(CONTEXT)),
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-a", input::SelectAll, Some(CONTEXT)),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("ctrl-a", input::SelectAll, Some(CONTEXT)),
    ]);
}

/// The content format of the text view.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum TextViewFormat {
    /// Markdown view
    Markdown,
    /// HTML view
    Html,
}

/// The state of a TextView.
pub struct TextViewState {
    pub(super) focus_handle: FocusHandle,
    pub(super) entity_id: gpui::EntityId,
    pub(super) list_state: ListState,

    /// The bounds of the text view
    bounds: Bounds<Pixels>,

    pub(super) selectable: bool,
    pub(super) scrollable: bool,
    pub(super) text_view_style: TextViewStyle,
    pub(super) code_block_actions: Option<std::sync::Arc<CodeBlockActionsFn>>,

    pub(super) is_selecting: bool,
    multi_click_selection: Option<TextViewMultiClickSelection>,
    selected_text_override: Option<String>,
    select_all: bool,
    pub(super) auto_scroll: AutoScroll,

    pub(super) parsed_content: ParsedContent,
    /// Content format (markdown / html), used to parse synchronously on the
    /// main thread for full-replace updates.
    format: TextViewFormat,
    text: String,
    parsed_error: Option<SharedString>,
    /// Counts full replaces, so an append result computed for replaced text is recognized
    /// and dropped.
    generation: usize,
    tx: Sender<ParseRequest>,
    _parse_task: Task<()>,
    _receive_task: Task<()>,
}

impl TextViewState {
    /// Create a Markdown TextViewState.
    pub fn markdown(text: &str, cx: &mut Context<Self>) -> Self {
        Self::new(TextViewFormat::Markdown, text, cx)
    }

    /// Create a HTML TextViewState.
    pub fn html(text: &str, cx: &mut Context<Self>) -> Self {
        Self::new(TextViewFormat::Html, text, cx)
    }

    /// Create a new TextViewState.
    fn new(format: TextViewFormat, text: &str, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        let entity_id = cx.entity_id();

        let (tx, rx) = unbounded::<ParseRequest>();
        let (tx_result, rx_result) = unbounded::<AppendResult>();
        let _receive_task = cx.spawn({
            async move |weak_self, cx| {
                while let Ok(AppendResult { generation, result }) = rx_result.recv().await {
                    _ = weak_self.update(cx, |state, cx| {
                        // The text was replaced while this append was being parsed.
                        if generation != state.generation {
                            return;
                        }
                        match result {
                            Ok(content) => {
                                state.parsed_content = content;
                                state.parsed_error = None;
                            }
                            Err(err) => {
                                state.parsed_error = Some(err);
                            }
                        }
                        // Don't interrupt an active drag-selection; the stored
                        // positions remain valid for append-only updates and will
                        // self-correct on the next mouse-move event.
                        if !state.is_selecting {
                            state.reset_selection();
                        }
                        cx.notify();
                    });
                }
            }
        });

        let _parse_task = cx.background_spawn(UpdateFuture::new(format, rx, tx_result));

        let mut this = Self {
            focus_handle,
            entity_id,
            bounds: Bounds::default(),
            multi_click_selection: None,
            selected_text_override: None,
            select_all: false,
            selectable: false,
            scrollable: false,
            // Measure all blocks (not just visible ones) so the scrollbar
            // thumb size stays stable. Without this, off-screen blocks count
            // as zero height until scrolled into view, which makes the
            // scrollbar jitter as more blocks get measured during scrolling.
            list_state: ListState::new(0, gpui::ListAlignment::Top, px(1000.)).measure_all(),
            text_view_style: TextViewStyle::default(),
            code_block_actions: None,
            is_selecting: false,
            auto_scroll: AutoScroll::default(),
            parsed_content: Default::default(),
            format,
            parsed_error: None,
            generation: 0,
            text: text.to_string(),
            tx,
            _parse_task,
            _receive_task,
        };
        this.increment_update(&text, false, cx);
        this
    }

    /// Get the text content.
    pub(crate) fn source(&self) -> SharedString {
        self.parsed_content.document.source.clone()
    }

    /// Set whether the text is selectable, default false.
    pub fn selectable(mut self, selectable: bool) -> Self {
        self.selectable = selectable;
        self
    }

    /// Set whether the text is selectable, default false.
    pub fn set_selectable(&mut self, selectable: bool, cx: &mut Context<Self>) {
        self.selectable = selectable;
        cx.notify();
    }

    /// Set whether the text is selectable, default false.
    pub fn scrollable(mut self, scrollable: bool) -> Self {
        self.scrollable = scrollable;
        self
    }

    /// Set whether the text is selectable, default false.
    pub fn set_scrollable(&mut self, scrollable: bool, cx: &mut Context<Self>) {
        if !scrollable {
            self.reset_selection();
        }
        self.scrollable = scrollable;
        cx.notify();
    }

    /// Set the text content.
    pub fn set_text(&mut self, text: &str, cx: &mut Context<Self>) {
        if self.text.as_str() == text {
            return;
        }

        self.text.clear();
        self.text.push_str(text);
        self.parsed_error = None;
        self.increment_update(text, false, cx);
    }

    /// Append partial text content to the existing text.
    pub fn push_str(&mut self, new_text: &str, cx: &mut Context<Self>) {
        if new_text.is_empty() {
            return;
        }
        self.text.push_str(new_text);
        self.increment_update(new_text, true, cx);
    }

    /// Return the selected text.
    pub fn selected_text(&self) -> String {
        if self.select_all {
            return self.parsed_content.document.text();
        }

        if let Some(text) = &self.selected_text_override {
            return text.clone();
        }

        self.parsed_content.document.selected_text()
    }

    /// Parse `text` as the whole content, or as a chunk added to it when `append` is set.
    ///
    /// A replace is applied before this returns and becomes the document later appends extend;
    /// an append is parsed in the background and applied when its result arrives.
    fn increment_update(&mut self, text: &str, append: bool, cx: &mut Context<Self>) {
        let update_options = UpdateOptions {
            append,
            pending_text: text.to_string(),
            highlight_theme: cx.theme().highlight_theme.clone(),
        };

        // Full-replace updates (initial content / `set_text`) parse
        // synchronously on the main thread so the first layout already has the
        // correct height. Otherwise parsing finishes later on a background task
        // and the first layout sees an empty `parsed_content` (~0 height); when
        // this `TextView` is an item inside an outer `list` with `measure_all`,
        // off-screen items get measured at that empty height and the total
        // content height keeps growing as items scroll into view; the scrollbar
        // thumb jitters. Streaming appends stay async to keep parsing every
        // chunk off the main thread.
        if !append {
            self.generation += 1;
            let base = match parse_content(self.format, ParsedContent::default(), &update_options) {
                Ok(content) => {
                    self.parsed_content = content.clone();
                    self.parsed_error = None;
                    if !self.is_selecting {
                        self.reset_selection();
                    }
                    content
                }
                Err(err) => {
                    self.parsed_error = Some(err);
                    // Without blocks the next append parses this text again as a whole.
                    ParsedContent {
                        document: ParsedDocument {
                            source: update_options.pending_text.into(),
                            blocks: Vec::new(),
                        },
                        ..Default::default()
                    }
                }
            };
            // The background parser appends to its own copy of the document, so it has to
            // learn about a replace it did not parse.
            _ = self.tx.try_send(ParseRequest::Rebase {
                generation: self.generation,
                content: Box::new(base),
            });
            cx.notify();
            return;
        }

        _ = self.tx.try_send(ParseRequest::Append(update_options));
    }

    /// Save bounds and unselect if bounds changed.
    pub(super) fn update_bounds(&mut self, bounds: Bounds<Pixels>) {
        if self.bounds.size != bounds.size {
            self.reset_selection();
        }
        self.bounds = bounds;
    }

    pub(super) fn bounds(&self) -> Bounds<Pixels> {
        self.bounds
    }

    /// Whether this view has a view-local selection (select-all, multi-click, or override),
    /// independent of the window-level selection.
    pub(super) fn has_view_selection(&self) -> bool {
        self.select_all
            || self.multi_click_selection.is_some()
            || self.selected_text_override.is_some()
    }

    pub(super) fn stop_auto_scroll(&mut self) {
        self.auto_scroll.stop();
    }

    fn reset_selection(&mut self) {
        self.multi_click_selection = None;
        self.selected_text_override = None;
        self.select_all = false;
        self.is_selecting = false;
        self.auto_scroll.stop();
        // Clear the inline selection state synchronously, so offscreen
        // (virtualized) views that won't repaint don't leak stale selection
        // text into a new cross-view copy.
        self.parsed_content.document.clear_selection();
    }

    /// Clear the current text selection.
    pub fn clear_selection(&mut self, cx: &mut Context<Self>) {
        self.reset_selection();
        cx.notify();
    }

    pub(super) fn scroll_offset(&self) -> Point<Pixels> {
        if self.scrollable {
            self.list_state.scroll_px_offset_for_scrollbar()
        } else {
            Point::default()
        }
    }

    /// Select all rendered text in this view.
    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        self.multi_click_selection = None;
        self.selected_text_override = None;
        self.select_all = true;
        self.is_selecting = false;
        self.auto_scroll.stop();
        cx.notify();
    }

    pub(crate) fn set_multi_click_selection(
        &mut self,
        pos: Point<Pixels>,
        kind: TextViewMultiClickKind,
        selected_text: String,
    ) {
        let scroll_offset = self.scroll_offset();
        let pos = pos - self.bounds.origin - scroll_offset;
        self.multi_click_selection = Some(TextViewMultiClickSelection { pos, kind });
        self.selected_text_override = Some(selected_text);
        self.select_all = false;
        self.is_selecting = false;
        self.auto_scroll.stop();
    }

    pub(super) fn set_auto_scroll(&mut self, delta: Option<Pixels>, cx: &mut Context<Self>) {
        self.auto_scroll.set(delta, cx, |delta, state, cx| {
            state.list_state.scroll_by(delta);
            cx.notify();
        });
    }

    /// Return the window selection (anchor, cursor) in window coordinates if
    /// this view participates in it.
    ///
    /// Single-view fast path: when both endpoints are anchored inside one
    /// TextView, only that view participates (identical to the previous
    /// per-view behavior).
    pub(crate) fn selection_points(
        &self,
        window: &Window,
        cx: &App,
    ) -> Option<(Point<Pixels>, Point<Pixels>)> {
        if !self.selectable {
            return None;
        }
        let root = window.root::<crate::Root>().flatten()?;
        let selection = &root.read(cx).text_selection;
        if let Some(view_id) = selection.single_view() {
            if view_id != self.entity_id {
                return None;
            }
        }
        selection.resolved_points(cx)
    }

    pub(crate) fn has_selection(&self, window: &Window, cx: &App) -> bool {
        self.has_view_selection() || self.selection_points(window, cx).is_some()
    }

    pub(super) fn on_action_select_all(
        &mut self,
        _: &SelectAll,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.selectable {
            cx.propagate();
            return;
        }

        self.select_all(cx);
    }

    pub(crate) fn is_selectable(&self) -> bool {
        self.selectable
    }

    pub(crate) fn is_all_selected(&self) -> bool {
        self.select_all
    }

    pub(crate) fn multi_click_selection(&self) -> Option<TextViewMultiClickSelection> {
        let scroll_offset = self.scroll_offset();
        self.multi_click_selection.map(|selection| {
            let pos = selection.pos + scroll_offset + self.bounds.origin;
            TextViewMultiClickSelection { pos, ..selection }
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct TextViewMultiClickSelection {
    pub(crate) pos: Point<Pixels>,
    pub(crate) kind: TextViewMultiClickKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TextViewMultiClickKind {
    Word,
    Paragraph,
}

impl Render for TextViewState {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = cx.entity();
        let document = self.parsed_content.document.clone();
        let mut node_cx = self.parsed_content.node_cx.clone();

        node_cx.code_block_actions = self.code_block_actions.clone();
        node_cx.style = self.text_view_style.clone();

        v_flex()
            .size_full()
            .map(|this| match &mut self.parsed_error {
                None => this.child(document.render_root(
                    if self.scrollable {
                        Some(self.list_state.clone())
                    } else {
                        None
                    },
                    &node_cx,
                    window,
                    cx,
                )),
                Some(err) => this.child(
                    v_flex()
                        .gap_1()
                        .child("Failed to parse content")
                        .child(err.to_string()),
                ),
            })
            .on_prepaint(move |bounds, window, cx| {
                let size_changed = state.read(cx).bounds().size != bounds.size;
                let id = state.entity_id();
                state.update(cx, |state, _| {
                    state.update_bounds(bounds);
                });
                if size_changed {
                    if let Some(root) = window.root::<crate::Root>().flatten() {
                        root.update(cx, |root, cx| {
                            root.clear_text_selection_for_resized_view(id, cx);
                        });
                    }
                }
            })
    }
}

#[derive(Clone, PartialEq, Default)]
pub(crate) struct ParsedContent {
    pub(crate) document: ParsedDocument,
    pub(crate) node_cx: node::NodeContext,
}

/// A message to the background parser; messages are handled in the order they were sent.
enum ParseRequest {
    /// Replace the document that appends extend. Emits no result: the view already shows it.
    Rebase {
        generation: usize,
        content: Box<ParsedContent>,
    },
    /// Parse a chunk onto the current document and emit an [`AppendResult`].
    Append(UpdateOptions),
}

/// The outcome of one append, tagged with the replace generation it was built on.
struct AppendResult {
    generation: usize,
    result: Result<ParsedContent, SharedString>,
}

/// The background parser: applies [`ParseRequest`]s to its own copy of the document.
struct UpdateFuture {
    format: TextViewFormat,
    content: ParsedContent,
    generation: usize,
    rx: Pin<Box<Receiver<ParseRequest>>>,
    tx_result: Sender<AppendResult>,
}

impl UpdateFuture {
    /// Create a parser with an empty document that reads `rx` and reports appends to `tx_result`.
    fn new(
        format: TextViewFormat,
        rx: Receiver<ParseRequest>,
        tx_result: Sender<AppendResult>,
    ) -> Self {
        Self {
            format,
            content: Default::default(),
            generation: 0,
            rx: Box::pin(rx),
            tx_result,
        }
    }
}

impl Future for UpdateFuture {
    type Output = ();

    /// Handle every queued request; completes when the view drops its sender.
    fn poll(mut self: Pin<&mut Self>, cx: &mut std::task::Context<'_>) -> Poll<Self::Output> {
        loop {
            match self.rx.as_mut().poll_next(cx) {
                Poll::Ready(Some(ParseRequest::Rebase {
                    generation,
                    content,
                })) => {
                    self.generation = generation;
                    self.content = *content;
                }
                Poll::Ready(Some(ParseRequest::Append(options))) => {
                    // Process immediately without debounce
                    let result = parse_content(self.format, self.content.clone(), &options);
                    if let Ok(content) = &result {
                        self.content = content.clone();
                    }
                    _ = self.tx_result.try_send(AppendResult {
                        generation: self.generation,
                        result,
                    });
                }
                Poll::Ready(None) => return Poll::Ready(()),
                Poll::Pending => return Poll::Pending,
            }
        }
    }
}

struct UpdateOptions {
    pending_text: String,
    append: bool,
    highlight_theme: std::sync::Arc<HighlightTheme>,
}

/// Parse `options.pending_text` into `content`, replacing it or, with `options.append`,
/// extending it.
///
/// An append parses the last block again together with the new text, because the chunk may
/// continue that block. When that block has no source span (HTML blocks never do), the whole
/// accumulated source is parsed again and replaces every block. Link definitions follow their
/// blocks: the ones before the text parsed again are kept and win over later ones for the same
/// identifier, the rest stay only for identifiers left without a definition. Returns the
/// parser's error message when the text cannot be parsed.
fn parse_content(
    format: TextViewFormat,
    mut content: ParsedContent,
    options: &UpdateOptions,
) -> Result<ParsedContent, SharedString> {
    let mut node_cx = NodeContext {
        ..NodeContext::default()
    };

    // Where the text to parse again starts in the current source.
    let reparse_start = if options.append {
        match content.document.blocks.pop() {
            Some(last_block) => match last_block.span() {
                Some(span) => Some(span.start),
                None => {
                    // The block cannot be located in the source, so rebuild all of them.
                    content.document.blocks.clear();
                    Some(0)
                }
            },
            // Text without blocks (blank lines) still counts towards the block spans.
            None => Some(0),
        }
    } else {
        None
    };

    let mut source = String::new();
    if let Some(start) = reparse_start {
        node_cx.offset = start;
        source.push_str(&content.document.source[start..]);
    }
    source.push_str(&options.pending_text);

    let new_document = match format {
        TextViewFormat::Markdown => {
            format::markdown::parse(&source, &mut node_cx, &options.highlight_theme)
        }
        TextViewFormat::Html => format::html::parse(&source, &mut node_cx),
    }?;

    if options.append {
        content.document.source =
            format!("{}{}", content.document.source, options.pending_text).into();
        content.document.blocks.extend(new_document.blocks);
    } else {
        content.document = new_document;
    }
    // A definition in the text parsed again may have been cut short by the end of a chunk, so
    // its earlier reading must not count as the first definition of its identifier.
    let start = reparse_start.unwrap_or(0);
    let (kept, outdated) = std::mem::take(&mut content.node_cx.link_refs)
        .into_iter()
        .partition(|(_, definition)| definition.start < start);
    content.node_cx.link_refs = kept;
    // Rendering resolves reference links from the content's own context, not the parser's.
    for (identifier, definition) in node_cx.link_refs {
        content.node_cx.add_ref(identifier, definition);
    }
    // A chunk can also break a definition, for example with a title that is still open. Blocks
    // parsed before it already show the link, so it keeps its address until a definition arrives.
    for (identifier, definition) in outdated {
        content.node_cx.add_ref(
            identifier,
            LinkDefinition {
                start: usize::MAX,
                ..definition
            },
        );
    }

    Ok(content)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;

    #[gpui::test]
    fn set_text_then_push_str_appends_to_replaced_content(cx: &mut TestAppContext) {
        cx.update(crate::init);
        let state = cx.update(|cx| cx.new(|cx| TextViewState::markdown("old", cx)));
        cx.run_until_parked();

        state.update(cx, |state, cx| {
            state.set_text("", cx);
            state.push_str("new", cx);
            state.push_str(" text", cx);
        });
        cx.run_until_parked();

        state.read_with(cx, |state, _| {
            assert_eq!(state.text.as_str(), "new text");
            assert_eq!(state.source().as_str(), "new text");
        });

        state.update(cx, |state, cx| {
            state.set_text("", cx);
        });
        cx.run_until_parked();

        state.read_with(cx, |state, _| {
            assert_eq!(state.text.as_str(), "");
            assert_eq!(state.source().as_str(), "");
        });
    }

    /// Catches an append that starts from the background parser's own stale document instead of
    /// the text already shown: the initial or replaced content would vanish on the first chunk.
    #[gpui::test]
    fn push_str_keeps_initial_and_replaced_text(cx: &mut TestAppContext) {
        cx.update(crate::init);
        let state = cx.update(|cx| cx.new(|cx| TextViewState::markdown("hello", cx)));
        cx.run_until_parked();

        state.update(cx, |state, cx| state.push_str(" world", cx));
        cx.run_until_parked();
        let after_initial = state.read_with(cx, |state, _| state.source().to_string());

        state.update(cx, |state, cx| state.set_text("fresh", cx));
        state.update(cx, |state, cx| state.push_str(" start", cx));
        cx.run_until_parked();
        let after_replace = state.read_with(cx, |state, _| state.source().to_string());

        assert_eq!(
            [after_initial.as_str(), after_replace.as_str()],
            ["hello world", "fresh start"]
        );
    }

    /// Catches applying an append result that was still in flight when `set_text` ran: the view
    /// would jump back from the replacement to the text it replaced.
    #[gpui::test]
    fn set_text_drops_an_append_still_in_flight(cx: &mut TestAppContext) {
        cx.update(crate::init);
        let state = cx.update(|cx| cx.new(|cx| TextViewState::markdown("old", cx)));
        cx.run_until_parked();

        state.update(cx, |state, cx| {
            state.push_str(" chunk", cx);
            state.set_text("fresh", cx);
        });
        cx.run_until_parked();

        state.read_with(cx, |state, _| {
            assert_eq!(state.source().as_str(), "fresh");
        });
    }

    /// Catches parsing the first chunk apart from leading blank text that produced no block: the
    /// block spans would miss that prefix, and the next chunk would repeat an earlier paragraph.
    #[gpui::test]
    fn push_str_after_blank_text_does_not_repeat_blocks(cx: &mut TestAppContext) {
        cx.update(crate::init);
        let state = cx.update(|cx| cx.new(|cx| TextViewState::markdown("\n\n\n\n", cx)));
        cx.run_until_parked();

        state.update(cx, |state, cx| {
            state.push_str("a\n\nb", cx);
            state.push_str("c", cx);
        });
        cx.run_until_parked();

        state.read_with(cx, |state, _| {
            assert_eq!(state.source().as_str(), "\n\n\n\na\n\nbc");
            assert_eq!(state.parsed_content.document.to_markdown(), "a\n\nbc");
        });
    }

    /// Catches `parse_content` discarding the last parsed block when it carries no source span, or
    /// parsing the new chunk apart from it: every chunk streamed into an HTML view would erase the
    /// ones before it, or a tag split between two chunks would break its text in two.
    #[gpui::test]
    fn push_str_keeps_earlier_html_chunks(cx: &mut TestAppContext) {
        cx.update(crate::init);
        let state = cx.update(|cx| cx.new(|cx| TextViewState::html("", cx)));

        for chunk in ["<p>one</p>", "<p>tw", "o</p>"] {
            state.update(cx, |state, cx| state.push_str(chunk, cx));
            cx.run_until_parked();
        }

        state.update(cx, |state, cx| state.select_all(cx));
        state.read_with(cx, |state, _| {
            assert_eq!(state.source().as_str(), "<p>one</p><p>two</p>");
            let text = state.selected_text();
            assert_eq!(text.split_whitespace().collect::<Vec<_>>(), ["one", "two"]);
        });
    }

    #[gpui::test]
    fn select_all_returns_rendered_text(cx: &mut TestAppContext) {
        cx.update(crate::init);
        let state = cx.update(|cx| cx.new(|cx| TextViewState::markdown("**quick** value", cx)));
        cx.run_until_parked();

        state.update(cx, |state, cx| {
            state.select_all(cx);
        });

        state.read_with(cx, |state, _| {
            assert!(state.has_view_selection());
            assert_eq!(state.selected_text().trim(), "quick value");
        });

        state.update(cx, |state, cx| {
            state.clear_selection(cx);
        });

        state.read_with(cx, |state, _| {
            assert!(!state.has_view_selection());
            assert_eq!(state.selected_text(), "");
        });
    }

    /// Catches `parse_content` discarding the link definitions the parser collected: a click on
    /// a Markdown reference link would open an empty address instead of the defined one.
    #[gpui::test]
    fn a_reference_link_opens_its_definition(cx: &mut TestAppContext) {
        /// A window root that shows one text view.
        struct Host(gpui::Entity<TextViewState>);
        impl Render for Host {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                gpui::div()
                    .size_full()
                    .child(crate::text::TextView::new(&self.0))
            }
        }

        cx.update(crate::init);
        let mut opened = Vec::new();
        for source in [
            "[documentation](https://example.com/inline)",
            "[documentation][d]\n\n[d]: https://example.com/reference",
        ] {
            let window =
                cx.add_window(|_, cx| Host(cx.new(|cx| TextViewState::markdown(source, cx))));
            let mut cx = gpui::VisualTestContext::from_window(window.into(), cx);
            cx.update(|window, _| window.refresh());
            cx.run_until_parked();
            cx.simulate_click(gpui::point(px(10.), px(10.)), gpui::Modifiers::default());
            opened.push(cx.opened_url());
        }
        // `opened_url` keeps the last address, so each source needs its own.
        assert_eq!(
            opened,
            [
                Some("https://example.com/inline".to_string()),
                Some("https://example.com/reference".to_string()),
            ]
        );
    }

    /// Streams `chunks` into a Markdown view, clicks the link at the start of its first line and
    /// returns the address that was opened last. `cx` keeps that address between calls, so every
    /// call needs an address of its own.
    fn address_opened_after(chunks: &[&str], cx: &mut TestAppContext) -> Option<String> {
        /// A window root that shows one text view.
        struct Host(gpui::Entity<TextViewState>);
        impl Render for Host {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                gpui::div()
                    .size_full()
                    .child(crate::text::TextView::new(&self.0))
            }
        }

        let state = cx.update(|cx| cx.new(|cx| TextViewState::markdown(chunks[0], cx)));
        for chunk in &chunks[1..] {
            state.update(cx, |state, cx| state.push_str(chunk, cx));
            cx.run_until_parked();
        }
        let window = cx.add_window(|_, _| Host(state));
        let mut cx = gpui::VisualTestContext::from_window(window.into(), cx);
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        cx.simulate_click(gpui::point(px(10.), px(10.)), gpui::Modifiers::default());
        cx.opened_url()
    }

    /// Catches `NodeContext::add_ref` letting a repeated definition replace the first one: the
    /// link would open the second address, while CommonMark 0.31.2 section 4.7 says the first
    /// matching definition takes precedence.
    #[gpui::test]
    fn the_first_of_two_link_definitions_wins(cx: &mut TestAppContext) {
        cx.update(crate::init);
        let opened = address_opened_after(
            &[
                "[documentation][d]\n\n[d]: https://example.com/first\n\n[d]: https://example.com/second",
            ],
            cx,
        );
        assert_eq!(opened.as_deref(), Some("https://example.com/first"));
    }

    /// Catches `parse_content` merging the definitions of an append without regard to where they
    /// stand: keeping every known one would leave a link on the half of an address that arrived
    /// first, replacing every known one would let a later definition win over the first.
    #[gpui::test]
    fn an_append_replaces_only_the_definition_it_continues(cx: &mut TestAppContext) {
        cx.update(crate::init);
        let split = address_opened_after(
            &["[documentation][d]\n\n[d]: https://exa", "mple.com/split"],
            cx,
        );
        let repeated = address_opened_after(
            &[
                "[documentation][d]\n\n[d]: https://example.com/earlier\n\n",
                "[d]: https://exa",
                "mple.com/later",
            ],
            cx,
        );
        assert_eq!(
            [split.as_deref(), repeated.as_deref()],
            [
                Some("https://example.com/split"),
                Some("https://example.com/earlier"),
            ]
        );
    }

    /// Catches `parse_content` forgetting a definition that a chunk broke: a link already shown
    /// would open an empty address while the title is streaming in. The broken definition must
    /// not count as the first one either, or it would win over a valid one that follows.
    #[gpui::test]
    fn a_broken_definition_serves_until_a_valid_one_arrives(cx: &mut TestAppContext) {
        cx.update(crate::init);
        let broken = address_opened_after(
            &[
                "[documentation][d]\n\n[d]: https://example.com/broken",
                " \"open title",
            ],
            cx,
        );
        let replaced = address_opened_after(
            &[
                "[documentation][d]\n\n[d]: https://example.com/outdated",
                " \"open title\n\n",
                "next paragraph\n\n",
                "[d]: https://example.com/valid",
            ],
            cx,
        );
        assert_eq!(
            [broken.as_deref(), replaced.as_deref()],
            [
                Some("https://example.com/broken"),
                Some("https://example.com/valid"),
            ]
        );
    }
}

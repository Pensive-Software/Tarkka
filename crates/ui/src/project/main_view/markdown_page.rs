//! A Markdown file as a page to read, which follows its document as that's edited.

use std::{cell::Cell, collections::BTreeSet, rc::Rc, time::Duration};

use components::{MarkdownText, SmoothScroll};
use gpui::{
    App, Context, Entity, FocusHandle, Focusable, ListAlignment, ListState, Pixels, Subscription,
    Task, Window, canvas, div, list, prelude::*, px,
};
use model::{Document, DocumentEvent};
use theme::{ActiveTheme, Dp, WindowTheme, dp};

use crate::{
    editor::Save,
    key_binding,
    list_splice::splice_changed,
    reading::{GoToEnd, GoToTop, PageDown, PageUp},
    view_callback_with,
    written::Written,
};

/// How wide its text gets, as a pull request's description does.
const WIDEST: Dp = dp(760.);
const PADDING_X: Dp = dp(24.);
const PADDING_TOP: Dp = dp(22.);
const PADDING_BOTTOM: Dp = dp(28.);
const GLIDE: Duration = Duration::from_millis(200);
const CONTEXT: &str = "MarkdownPage";
/// How far past the page the list lays out blocks, so scrolling doesn't show gaps.
#[expect(
    clippy::disallowed_methods,
    reason = "measured against the viewport in pixels"
)]
const OVERDRAW: Pixels = px(400.);

pub(crate) fn bind_keys(cx: &mut App) {
    let page = Some(CONTEXT);
    cx.bind_keys([
        key_binding("pageup", PageUp, page, cx),
        key_binding("pagedown", PageDown, page, cx),
        key_binding("shift-space", PageUp, page, cx),
        key_binding("space", PageDown, page, cx),
        key_binding("home", GoToTop, page, cx),
        key_binding("end", GoToEnd, page, cx),
        key_binding("secondary-s", Save, page, cx),
    ]);
}

pub(in crate::project) struct MarkdownPage {
    document: Entity<Document>,
    written: Written,
    /// Reads the text as it was when this started.
    reading: Option<Task<()>>,
    /// Whether the text changed since then.
    behind: bool,
    /// The sections that were opened or closed.
    turned: BTreeSet<usize>,
    /// Has an item for each block.
    list: ListState,
    scroll: SmoothScroll<ListState>,
    /// How wide the page is, which each frame measures before it draws the blocks.
    width: Rc<Cell<Pixels>>,
    focus_handle: FocusHandle,
    _followed: Subscription,
}

impl Focusable for MarkdownPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl MarkdownPage {
    pub fn new(document: Entity<Document>, cx: &mut Context<Self>) -> Self {
        let followed = cx.subscribe(&document, |this, _, event, cx| match event {
            DocumentEvent::Changed(_) => this.follow(cx),
            DocumentEvent::ReadAgain | DocumentEvent::Saved { .. } => {}
        });
        let list = ListState::new(0, ListAlignment::Top, OVERDRAW);
        let mut this = Self {
            document,
            written: Written::default(),
            reading: None,
            behind: false,
            turned: BTreeSet::new(),
            scroll: SmoothScroll::of(list.clone()),
            list,
            width: Rc::default(),
            focus_handle: cx.focus_handle(),
            _followed: followed,
        };
        this.read(cx);
        this
    }

    /// Waits for what's being read, so typing never has more than one reading at once.
    fn follow(&mut self, cx: &mut Context<Self>) {
        match self.reading {
            Some(_) => self.behind = true,
            None => self.read(cx),
        }
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        self.behind = false;
        let text = self.document.read(cx).text().clone();
        let read = cx.background_spawn(async move {
            let document = markdown::Document::file(&text.to_string());
            let looks = Written::new(document.clone())
                .coloring(None)
                .map(|color| color());
            (document, looks.unwrap_or_default())
        });
        self.reading = Some(cx.spawn(async move |this, cx| {
            let (document, looks) = read.await;
            this.update(cx, |this, cx| {
                this.reading = None;
                let blocks = &this.written.document.blocks;
                match blocks.is_empty() {
                    // Splicing would put them above the scroll position, and so show the last.
                    true => this.list.reset(document.blocks.len()),
                    false => splice_changed(&this.list, blocks, &document.blocks, PartialEq::eq),
                }
                this.written.document = document.into();
                this.written.look = looks.into();
                if this.behind {
                    this.read(cx);
                }
                cx.notify();
            })
            .ok();
        }));
    }

    fn turn_section(&mut self, section: usize, cx: &mut Context<Self>) {
        if !self.turned.remove(&section) {
            self.turned.insert(section);
        }
        cx.notify();
    }

    fn page_by(&mut self, pages: f32, window: &Window, cx: &mut Context<Self>) {
        // A line already read stays in view.
        let line = window.density(cx).body.height_of_lines(1, window);
        let page = (self.list.viewport_bounds().size.height - line).max(line);
        self.scroll_to(self.scroll.headed() - page * pages, window, cx);
    }

    fn scroll_to(&mut self, to: Pixels, window: &Window, cx: &mut Context<Self>) {
        match cx.reduce_motion() {
            true => self.scroll.jump_to(to),
            false => self.scroll.glide_to(to, GLIDE, window, cx),
        }
        cx.notify();
    }

    fn draw_block(
        &self,
        block: usize,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let rem = window.rem_size();
        let around = (PADDING_X * 2.).to_pixels(rem);
        let width = (self.width.get() - around).clamp(Pixels::ZERO, WIDEST.to_pixels(rem));
        let last = self.written.document.blocks.len() - 1;
        let text = MarkdownText::new(("block", block), self.written.document.clone(), width)
            .blocks(block..block + 1)
            .look(self.written.look.clone())
            .turned(self.turned.iter().copied())
            .on_section(Rc::new(view_callback_with(
                cx,
                |this: &mut Self, section, _, cx| this.turn_section(section, cx),
            )));
        div()
            .flex()
            .justify_center()
            .px(PADDING_X)
            .w_full()
            .when(block == 0, |it| it.pt(PADDING_TOP))
            .when(block == last, |it| it.pb(PADDING_BOTTOM))
            .child(div().w(width).child(text))
    }
}

impl Render for MarkdownPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (page, width) = (cx.entity(), self.width.clone());
        div()
            .id("markdown-page")
            .debug_selector(|| "markdown-page".into())
            .key_context(CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &PageUp, window, cx| this.page_by(-1., window, cx)))
            .on_action(cx.listener(|this, _: &PageDown, window, cx| this.page_by(1., window, cx)))
            .on_action(
                cx.listener(|this, _: &GoToTop, window, cx| {
                    this.scroll_to(Pixels::ZERO, window, cx)
                }),
            )
            .on_action(cx.listener(|this, _: &GoToEnd, _, cx| {
                this.scroll.stop();
                this.list.scroll_to_end();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &Save, _, cx| {
                this.document.update(cx, |document, cx| document.save(cx))
            }))
            .relative()
            .size_full()
            .text_color(cx.theme().colors.text)
            .child(
                canvas(
                    move |bounds, _, _| width.set(bounds.size.width),
                    |_, (), _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .child(
                list(self.list.clone(), move |block, window, cx| {
                    page.update(cx, |page, cx| {
                        page.draw_block(block, window, cx).into_any_element()
                    })
                })
                .size_full(),
            )
            .child(self.scroll.wheel_layer_then(cx, |_, _, _| {}))
    }
}

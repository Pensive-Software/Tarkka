//! A Markdown file as a page to read, which follows its document as that's edited.

mod images;
mod links;

use std::{collections::BTreeSet, mem, path::PathBuf, rc::Rc, time::Duration};

use components::{MarkdownText, SmoothScroll, draw_again};
use gpui::{
    AnyElement, App, AvailableSpace, Bounds, Context, Entity, EventEmitter, FocusHandle, Focusable,
    ListAlignment, ListOffset, ListState, Pixels, Subscription, Task, Window, canvas, div, list,
    prelude::*, px, size,
};
use model::{Document, DocumentEvent, PullRequestLists};
use theme::{ActiveTheme, Dp, WindowTheme, dp};

use self::{images::FileImages, links::Target};
use crate::{
    editor::Save,
    key_binding,
    list_splice::splice_changed,
    project::shown_worktree::ShownWorktree,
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
/// How long the page keeps its width before every block is measured for it.
const SETTLES: Duration = Duration::from_millis(150);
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

/// A link to another file in the worktree was clicked.
pub(super) struct FollowedTo(pub PathBuf);

pub(in crate::project) struct MarkdownPage {
    worktree: ShownWorktree,
    document: Entity<Document>,
    written: Written,
    images: Rc<FileImages>,
    /// Reads the text as it was when this started.
    reading: Option<Task<()>>,
    /// Whether the text changed since then.
    behind: bool,
    /// Looks for the repository on the forge, once an image needs it.
    finding: Option<Task<()>>,
    /// The sections that were opened or closed.
    turned: BTreeSet<usize>,
    /// Where to scroll to once there are blocks.
    opens_at: Option<ListOffset>,
    /// Has an item for each block.
    list: ListState,
    scroll: SmoothScroll<ListState>,
    /// How wide the page is, which each frame measures before it lays out the blocks.
    width: Pixels,
    /// Whether one loaded, or failed to, since the last frame.
    image_settled: bool,
    /// Waits for the width to settle.
    settling: Option<Task<()>>,
    focus_handle: FocusHandle,
    _followed: Subscription,
}

impl EventEmitter<FollowedTo> for MarkdownPage {}

impl Focusable for MarkdownPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl MarkdownPage {
    pub fn new(
        worktree: ShownWorktree,
        document: Entity<Document>,
        top: Option<ListOffset>,
        cx: &mut Context<Self>,
    ) -> Self {
        let followed = cx.subscribe(&document, |this, _, event, cx| match event {
            DocumentEvent::Changed(_) => this.follow(cx),
            DocumentEvent::ReadAgain | DocumentEvent::Saved { .. } => {}
        });
        let list = ListState::new(0, ListAlignment::Top, OVERDRAW);
        let images = Rc::new(FileImages::new(&worktree, &document, cx));
        let mut this = Self {
            worktree,
            document,
            written: Written {
                images: Some(images.clone()),
                ..Written::default()
            },
            images,
            reading: None,
            behind: false,
            finding: None,
            turned: BTreeSet::new(),
            opens_at: top,
            scroll: SmoothScroll::of(list.clone()),
            list,
            width: Pixels::ZERO,
            image_settled: false,
            settling: None,
            focus_handle: cx.focus_handle(),
            _followed: followed,
        };
        this.read(cx);
        this
    }

    pub fn top(&self) -> ListOffset {
        self.opens_at
            .unwrap_or_else(|| self.list.logical_scroll_top())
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
                let top = this.list.logical_scroll_top();
                match blocks.is_empty() {
                    // Splicing would put them above the scroll position, and so show the last.
                    true => {
                        this.list.reset(document.blocks.len());
                        if let Some(top) = this.opens_at.take() {
                            this.list.scroll_to(top);
                        }
                    }
                    false => splice_changed(&this.list, blocks, &document.blocks, PartialEq::eq),
                }
                if blocks.len() == document.blocks.len() {
                    // Splicing the block at the top goes to its start, far up in a long list.
                    this.list.scroll_to(top);
                }
                this.written.document = document.into();
                this.written.look = looks.into();
                if this.behind {
                    this.read(cx);
                }
                this.find_forge(cx);
                cx.notify();
            })
            .ok();
        }));
    }

    /// Images on the web need to know which repository the file is in.
    fn find_forge(&mut self, cx: &mut Context<Self>) {
        let images = self.written.document.images();
        let on_web = images.into_iter().any(|it| self.images.is_on_the_web(it));
        if !on_web || self.finding.is_some() {
            return;
        }
        let (project, projects) = (self.worktree.project, &self.worktree.projects);
        let Some(list) = PullRequestLists::of_project(project, projects, cx) else {
            return;
        };
        let found = list.read(cx).find_repository(cx);
        self.finding = Some(cx.spawn(async move |this, cx| {
            let found = found.await;
            this.update(cx, |this, cx| {
                this.images.forge.replace(found);
                cx.notify();
            })
            .ok();
        }));
    }

    /// Measures every block once the width settles. One that isn't measured counts as having no
    /// height, so Page Up from the end would barely move, but measuring a long file in each frame
    /// of a drag makes the drag stutter.
    fn set_width(&mut self, width: Pixels, window: &Window, cx: &mut Context<Self>) {
        if self.width == width {
            return;
        }
        self.width = width;
        if self.settling.is_none() {
            // A list that measures every block can't be told to stop.
            let list = ListState::new(self.list.item_count(), ListAlignment::Top, OVERDRAW);
            list.scroll_to(self.list.logical_scroll_top());
            self.scroll = SmoothScroll::of(list.clone());
            self.list = list;
            draw_again(window);
        }
        self.settling = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SETTLES).await;
            this.update(cx, |this, cx| {
                this.settling = None;
                this.list = this.list.clone().measure_all();
                cx.notify();
            })
            .ok();
        }));
    }

    /// Keeps what's under an image where it is on the screen when the image loads and starts above it.
    fn hold_under_image(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (top, width) = (self.list.logical_scroll_top(), self.width);
        if !mem::take(&mut self.image_settled) || top.offset_in_item == Pixels::ZERO {
            return;
        }
        let Some(was) = self.list.bounds_for_item(top.item_ix) else {
            return;
        };
        let room = size(width.into(), AvailableSpace::MinContent);
        let mut block = self.draw_block(top.item_ix, window, cx).into_any_element();
        let grown = block.layout_as_root(room, window, cx).height - was.size.height;
        self.scroll.shift(-grown);
        self.list.scroll_to(ListOffset {
            offset_in_item: (top.offset_in_item + grown).max(Pixels::ZERO),
            ..top
        });
    }

    fn lay_out_blocks(
        page: &Entity<Self>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let blocks = page.update(cx, |page, cx| {
            page.hold_under_image(window, cx);
            page.set_width(bounds.size.width, window, cx);
            page.list.clone()
        });
        let page = page.clone();
        let mut blocks = list(blocks, move |block, window, cx| {
            page.update(cx, |page, cx| {
                page.draw_block(block, window, cx).into_any_element()
            })
        })
        .size_full()
        .into_any_element();
        blocks.prepaint_as_root(bounds.origin, bounds.size.into(), window, cx);
        blocks
    }

    fn turn_section(&mut self, section: usize, cx: &mut Context<Self>) {
        if !self.turned.remove(&section) {
            self.turned.insert(section);
        }
        cx.notify();
    }

    fn follow_link(&mut self, address: &str, cx: &mut Context<Self>) {
        let key = self.document.read(cx).key();
        match links::target(&key.path, address) {
            Target::Page => cx.open_url(address),
            Target::Heading(name) => {
                let blocks = &self.written.document.blocks;
                if let Some(block) = links::heading(blocks, &name) {
                    self.scroll.stop();
                    self.list.scroll_to(ListOffset {
                        item_ix: block,
                        offset_in_item: Pixels::ZERO,
                    });
                    cx.notify();
                }
            }
            Target::File(path) => {
                let found = self.worktree.projects.update(cx, |projects, cx| {
                    projects.find_linked(&self.worktree.path, path, cx)
                });
                cx.spawn(async move |this, cx| {
                    if let Ok(path) = found.await {
                        this.update(cx, |_, cx| cx.emit(FollowedTo(path))).ok();
                    }
                })
                .detach();
            }
        }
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
        let width = (self.width - around).clamp(Pixels::ZERO, WIDEST.to_pixels(rem));
        let last = self.written.document.blocks.len() - 1;
        let text = MarkdownText::new(("block", block), self.written.document.clone(), width)
            .blocks(block..block + 1)
            .look(self.written.look.clone())
            .images(self.written.images.clone())
            .turned(self.turned.iter().copied())
            .on_section(Rc::new(view_callback_with(
                cx,
                |this: &mut Self, section, _, cx| this.turn_section(section, cx),
            )))
            .on_link(Rc::new(view_callback_with(
                cx,
                |this: &mut Self, address: String, _, cx| this.follow_link(&address, cx),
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
        let page = cx.entity();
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
                    move |bounds, window, cx| Self::lay_out_blocks(&page, bounds, window, cx),
                    |_, mut blocks, window, cx| blocks.paint(window, cx),
                )
                .size_full(),
            )
            .child(self.scroll.wheel_layer_then(cx, |_, _, _| {}))
    }
}

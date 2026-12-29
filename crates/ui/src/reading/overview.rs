//! The top of a pull request's page: what it's called, where it merges and what was said about it.
//! The files follow it in the same scroll.

use std::{collections::BTreeSet, iter, mem, rc::Rc};

use components::{Avatar, DiffStat, FadeText, Icon, IconName, MarkdownText, height_at};
use gpui::{
    App, Context, Div, IntoElement, Pixels, SharedString, Size, Task, Window, div, prelude::*,
};
use markdown::Document;
use model::{KnownPullRequest, PullRequest, PullRequestSummary};
use theme::{ActiveTheme, Dp, IconSize, Typeset, WindowTheme, dp};

use super::{
    ReadingView,
    conversation::Conversation,
    loading::Loading,
    measure::Measured,
    status::{self, Status},
    step_bar,
};
use crate::{age::age, is_narrow, view_callback_with, written::Written};

/// How wide its text gets, as a comment does.
const WIDEST: Dp = dp(760.);
const PADDING_X: Dp = dp(24.);
const PADDING_BOTTOM: Dp = dp(28.);

pub(super) struct Overview {
    /// What it shows, which goes on being what the list has while it opens.
    pub known: KnownPullRequest,
    pub status: Status,
    description: Written,
    /// The sections of the description that were opened or closed.
    turned: BTreeSet<usize>,
    pub conversation: Conversation,
    /// How tall what's over the remarks is, and what that was measured from. `None` once
    /// something in it has changed.
    top: Option<(TopFrom, Pixels)>,
    /// `None` until it's measured.
    height: Option<Pixels>,
    /// Whether it's what is being read, rather than a file.
    pub being_read: bool,
    /// Colors the code in what was said.
    _coloring: Task<()>,
}

/// What the height of the part over the remarks depends on.
#[derive(PartialEq)]
struct TopFrom {
    page: Measured,
    updated: SharedString,
    /// Set until it's opened.
    opening: Option<Loading>,
}

impl Overview {
    /// With only what the list knows of it.
    pub fn new(pull: PullRequestSummary) -> Self {
        Self {
            known: KnownPullRequest::Listed(pull.into()),
            status: Status::default(),
            description: Written::default(),
            turned: BTreeSet::new(),
            conversation: Conversation::default(),
            top: None,
            height: None,
            being_read: true,
            _coloring: Task::ready(()),
        }
    }

    /// Shows everything about it, and leaves what was opened or folded that way. `issues` is what
    /// the address of a number such as `#12` starts with.
    pub fn show(&mut self, full: Rc<PullRequest>, issues: &str, cx: &mut Context<ReadingView>) {
        if self.is_opening() {
            self.status = Status::new(&full);
        }
        let description = Written::new(Document::comment_in(&full.description, issues));
        self.description = description.or_same(mem::take(&mut self.description));
        let was = mem::take(&mut self.conversation);
        self.conversation = Conversation::new(&full, issues).following(was);
        self.known = KnownPullRequest::Read(full);
        self.measure_again();
        self._coloring = self.color(cx);
    }

    fn is_opening(&self) -> bool {
        self.known.full().is_none()
    }

    /// Whether a check failed, as far as it's known.
    pub fn failed(&self) -> bool {
        self.known.full().is_some_and(|full| status::failed(full))
    }

    fn written(&mut self) -> impl Iterator<Item = &mut Written> {
        iter::once(&mut self.description).chain(self.conversation.written())
    }

    fn color(&mut self, cx: &mut Context<ReadingView>) -> Task<()> {
        let written = self.written().enumerate();
        let colorings = written.filter_map(|(at, written)| Some((at, written.coloring(None)?)));
        let colorings: Vec<_> = colorings.collect();
        if colorings.is_empty() {
            return Task::ready(());
        }
        let looks = cx.background_spawn(async move {
            let looks = colorings.into_iter().map(|(at, color)| (at, color()));
            looks.collect::<Vec<_>>()
        });
        cx.spawn(async move |view, cx| {
            let looks = looks.await;
            view.update(cx, |view: &mut ReadingView, cx| {
                for (at, look) in looks {
                    let overview = view.overview.as_mut();
                    if let Some(written) = overview.and_then(|it| it.written().nth(at)) {
                        written.look = look.into();
                    }
                }
                cx.notify();
            })
            .ok();
        })
    }

    /// Call it when something over the remarks changed.
    pub fn measure_again(&mut self) {
        self.top = None;
    }
}

impl ReadingView {
    pub(super) fn reads_overview(&self) -> bool {
        (self.overview.as_ref()).is_some_and(|overview| overview.being_read)
    }

    /// Whether only what the list knows of a pull request is here so far.
    pub(super) fn is_opening(&self) -> bool {
        (self.overview.as_ref()).is_some_and(Overview::is_opening)
    }

    /// `None` when it has none.
    pub(super) fn overview_height(&self) -> Option<Pixels> {
        self.overview.as_ref()?.height
    }

    /// Only drawing it tells how tall it is. Only for while the page draws.
    pub(super) fn measure_overview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(measured) = self.measurements(window, cx) else {
            return;
        };
        let Some(overview) = &self.overview else {
            return;
        };
        let inside = width_inside(measured.width, window);
        let from = TopFrom {
            page: measured,
            updated: self.updated(overview.known.pull(), cx),
            opening: overview.is_opening().then(|| self.loading.clone()),
        };
        let known = overview.top.as_ref().filter(|(known, _)| *known == from);
        let known = known.map(|(_, height)| *height);
        let top = known.unwrap_or_else(|| {
            let top = self.draw_top(overview, inside, is_narrow(window), cx);
            height_at(measured.width, top, window, cx)
        });
        let remarks_changed = self.measure_remarks(measured, inside, window, cx);
        if known.is_some() && !remarks_changed {
            return;
        }
        if let Some(overview) = &mut self.overview {
            overview.top = Some((from, top));
            let end = overview.conversation.place(top, cx.density(), window);
            overview.height = Some(end + PADDING_BOTTOM.to_pixels(window.rem_size()));
        }
        self.measured = None;
    }

    fn updated(&self, pull: &PullRequestSummary, cx: &Context<Self>) -> SharedString {
        let age = age(self.projects.read(cx).now(), pull.updated);
        match age.is_empty() {
            // The forge's clock can be ahead of this one.
            true => "updated just now".into(),
            false => format!("updated {age} ago").into(),
        }
    }

    fn turn_section(&mut self, section: usize, cx: &mut Context<Self>) {
        if let Some(overview) = &mut self.overview {
            if !overview.turned.remove(&section) {
                overview.turned.insert(section);
            }
            overview.measure_again();
        }
        cx.notify();
    }

    /// The parts of it that are on screen, for a page as large as `page` that's scrolled `scrolled`
    /// down.
    pub(super) fn draw_overview(
        &self,
        page: Size<Pixels>,
        scrolled: Pixels,
        window: &Window,
        cx: &Context<Self>,
    ) -> Vec<Div> {
        let Some((overview, height)) = self.overview.as_ref().zip(self.overview_height()) else {
            return Vec::new();
        };
        if scrolled >= height {
            return Vec::new();
        }
        let inside = width_inside(page.width, window);
        let shown = (scrolled, scrolled + page.height);
        let remarks = self.remarks_between(&overview.conversation, shown, inside, cx);
        let remarks = remarks.into_iter().map(|(top, card)| {
            let place = div().absolute().left(PADDING_X).top(top).w(inside);
            place.child(as_text(card, cx))
        });
        let ends = overview.top.as_ref().map(|(_, height)| *height);
        let top = (ends > Some(scrolled)).then(|| {
            let place = div().absolute().top_0().left_0().right_0();
            place.child(self.draw_top(overview, inside, is_narrow(window), cx))
        });
        top.into_iter().chain(remarks).collect()
    }

    /// Everything over the remarks, `inside` wide without the space around it.
    fn draw_top(
        &self,
        overview: &Overview,
        inside: Pixels,
        narrow: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let pull = overview.known.pull();
        let heading = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .typeset(cx.density().heading)
                    .text_color(theme.colors.text_strong)
                    .child(pull.title.clone()),
            )
            .child(self.about(pull, cx));
        let top = div().flex().flex_col().gap_4().w(inside).child(heading);
        let top = match overview.known.full() {
            None => top.children(self.instead_of_opened(narrow, cx)),
            Some(full) => {
                let top = top.child(self.draw_status(&overview.status, full, cx));
                self.draw_said(top, overview, inside, cx)
            }
        };
        as_text(div().w_full().px(PADDING_X).pt(dp(22.)).child(top), cx)
    }

    /// Adds its description to `top`, and the title of the conversation.
    fn draw_said(&self, top: Div, overview: &Overview, inside: Pixels, cx: &Context<Self>) -> Div {
        let conversation = &overview.conversation;
        let conversation =
            (!conversation.is_empty()).then(|| self.conversation_title(conversation, cx));
        let description = match overview.description.document.blocks.is_empty() {
            true => div()
                .text_color(cx.theme().colors.text_faint)
                .child("No description")
                .into_any_element(),
            false => {
                MarkdownText::new("description", overview.description.document.clone(), inside)
                    .look(overview.description.look.clone())
                    .turned(overview.turned.iter().copied())
                    .on_section(Rc::new(view_callback_with(
                        cx,
                        |this: &mut Self, section, _, cx| this.turn_section(section, cx),
                    )))
                    .into_any_element()
            }
        };
        top.child(description).children(conversation)
    }

    /// Who wrote it, where it merges, its size and age, and the way to its page.
    fn about(&self, pull: &PullRequestSummary, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let colors = &theme.colors;
        let part = || div().flex().min_w_0().items_center().gap(dp(6.));
        let icon = |name| Icon::new(name).size(IconSize::Small);
        let branch = |name: &SharedString| {
            div()
                .min_w_0()
                .font_family(theme.fonts.code.clone())
                .child(FadeText::new(name.clone(), |colors| colors.surface_app))
        };
        let url = pull.url.clone();
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(dp(14.))
            .gap_y(dp(6.))
            .typeset(cx.density().small)
            .text_color(colors.text_muted)
            .child(
                part()
                    .child(Avatar::new(pull.author.clone()).small())
                    .child(pull.author.clone()),
            )
            .child(
                part()
                    .max_w_full()
                    .child(icon(IconName::GitBranch).color(colors.text_muted))
                    .child(branch(&pull.head))
                    .child("into")
                    // A long name for the other gives way to it.
                    .child(branch(&pull.base).flex_none().max_w_1_2()),
            )
            .child(DiffStat::new(pull.added, pull.removed))
            .child(self.updated(pull, cx))
            .child(
                part()
                    .id("open-on-forge")
                    .debug_selector(|| "open-on-forge".into())
                    .cursor_pointer()
                    .text_color(colors.accent_fg)
                    .hover(|link| link.underline())
                    .child(icon(IconName::Globe).color(colors.accent_fg))
                    .child("Open on GitHub")
                    .on_click(move |_, _, cx| cx.open_url(&url)),
            )
    }

    /// Goes back to the top of the page.
    pub(super) fn go_to_overview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.read_overview(cx);
        self.glide(Pixels::ZERO, window, cx);
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    /// Goes to the end of the conversation, over what floats at the bottom of the page.
    pub(super) fn go_to_newest(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((overview, page)) = self.overview_height().zip(self.bounds.get()) else {
            return;
        };
        let covered = step_bar::room(window.density(cx)) - PADDING_BOTTOM + dp(8.);
        let end = overview + covered.to_pixels(window.rem_size()) - page.size.height;
        self.glide(end.max(Pixels::ZERO), window, cx);
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }
}

/// `part` as text to read, on a page of code.
fn as_text(part: impl IntoElement, cx: &App) -> Div {
    let theme = cx.theme();
    div()
        .font_family(theme.fonts.ui.clone())
        .typeset(cx.density().body)
        .text_color(theme.colors.text)
        .whitespace_normal()
        .child(part)
}

/// How wide what's in it is on a page `width` wide.
fn width_inside(width: Pixels, window: &Window) -> Pixels {
    let rem = window.rem_size();
    let inside = width - (PADDING_X * 2.).to_pixels(rem);
    inside.min(WIDEST.to_pixels(rem))
}

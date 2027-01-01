//! The top of a pull request's page: what it's called, where it merges and what was said about it.
//! The files follow it in the same scroll.

use std::{collections::BTreeSet, iter, mem, rc::Rc};

use components::{Avatar, DiffStat, FadeText, Icon, IconButton, IconName, MarkdownText, height_at};
use gpui::{
    App, Context, Div, IntoElement, Pixels, SharedString, Size, Task, Window, div, prelude::*,
};
use model::{KnownPullRequest, PullRequest, PullRequestSummary};
use theme::{ActiveTheme, Dp, IconSize, Typeset, WindowTheme, dp};

use super::{
    ReadingView,
    checks::{self, ChecksList},
    conversation::Conversation,
    facts::{COLUMN, column_top},
    loading::Loading,
    measure::Measured,
    step_bar,
};
use crate::{
    age::ago,
    is_narrow, view_callback_with,
    written::{Reader, Written},
};

/// How wide its text gets, as a comment does.
const WIDEST: Dp = dp(760.);
/// From this much of the page, there's room for a column beside the text.
const TWO_COLUMNS: Dp = dp(840.);
/// Where the text is narrower than this, what's under the title takes more than one line.
const ONE_LINE: Dp = dp(552.);
const PADDING_X: Dp = dp(24.);
const PADDING_BOTTOM: Dp = dp(28.);

pub(super) struct Overview {
    /// What it shows, which goes on being what the list has while it opens.
    pub known: KnownPullRequest,
    pub checks: ChecksList,
    pub description: Written,
    /// The sections of the description that were opened or closed.
    turned: BTreeSet<usize>,
    pub conversation: Conversation,
    /// How tall what's over and beside the remarks is, and what that was measured from. `None` once
    /// something in it has changed.
    around: Option<(AroundFrom, Around)>,
    /// `None` until it's measured.
    height: Option<Pixels>,
    /// Whether it's what is being read, rather than a file.
    pub being_read: bool,
    /// Colors the code in what was said.
    _coloring: Task<()>,
}

/// How tall the parts that go around the remarks are.
#[derive(Clone, Copy)]
struct Around {
    top: Pixels,
    /// Zero where there's no room for a column.
    column: Pixels,
}

/// What their heights depend on.
#[derive(PartialEq)]
struct AroundFrom {
    page: Measured,
    updated: SharedString,
    /// Set until it's opened.
    opening: Option<Loading>,
    not_changed: Option<SharedString>,
}

impl Overview {
    /// With only what the list knows of it.
    pub fn new(pull: PullRequestSummary) -> Self {
        Self {
            known: KnownPullRequest::Listed(pull.into()),
            checks: ChecksList::default(),
            description: Written::default(),
            turned: BTreeSet::new(),
            conversation: Conversation::default(),
            around: None,
            height: None,
            being_read: true,
            _coloring: Task::ready(()),
        }
    }

    /// Shows everything about it, and leaves what was opened or folded that way.
    pub fn show(&mut self, full: Rc<PullRequest>, reader: &Reader, cx: &mut Context<ReadingView>) {
        if self.is_opening() {
            self.checks = ChecksList::new(&full);
        }
        let description = reader.read(&full.description);
        self.description = description.or_same(mem::take(&mut self.description));
        let was = mem::take(&mut self.conversation);
        self.conversation = Conversation::new(&full, reader).following(was);
        self.known = KnownPullRequest::Read(full);
        self.measure_again();
        self._coloring = self.color(cx);
    }

    fn is_opening(&self) -> bool {
        self.known.full().is_none()
    }

    /// Whether a check failed, as far as it's known.
    pub fn failed(&self) -> bool {
        self.known.full().is_some_and(|full| checks::failed(full))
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
                    let overview = view.overview_mut();
                    if let Some(written) = overview.and_then(|it| it.written().nth(at)) {
                        written.look = look.into();
                    }
                }
                cx.notify();
            })
            .ok();
        })
    }

    /// Call it when something over or beside the remarks changed.
    pub fn measure_again(&mut self) {
        self.around = None;
    }

    /// Call it when the image at `source` loaded, which can make what shows it taller.
    pub fn image_settled(&mut self, source: &str) {
        if self.description.shows(source) {
            self.measure_again();
        }
        self.conversation.image_settled(source);
    }
}

impl ReadingView {
    pub(super) fn overview(&self) -> Option<&Overview> {
        Some(&self.pull_request.as_ref()?.overview)
    }

    pub(super) fn overview_mut(&mut self) -> Option<&mut Overview> {
        Some(&mut self.pull_request.as_mut()?.overview)
    }

    pub(super) fn reads_overview(&self) -> bool {
        self.overview().is_some_and(|overview| overview.being_read)
    }

    /// Whether only what the list knows of a pull request is here so far.
    pub(super) fn is_opening(&self) -> bool {
        self.overview().is_some_and(Overview::is_opening)
    }

    /// `None` when it has none.
    pub(super) fn overview_height(&self) -> Option<Pixels> {
        self.overview()?.height
    }

    /// Only drawing it tells how tall it is. Only for while the page draws.
    pub(super) fn measure_overview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(measured) = self.measurements(window, cx) else {
            return;
        };
        let Some(overview) = self.overview() else {
            return;
        };
        let layout = Layout::new(measured.width, window);
        let from = AroundFrom {
            page: measured,
            updated: self.updated(overview.known.pull(), cx),
            opening: overview.is_opening().then(|| self.loading.clone()),
            not_changed: self.not_changed(cx),
        };
        let known = overview.around.as_ref().filter(|(known, _)| *known == from);
        let known = known.map(|(_, around)| *around);
        let around = known.unwrap_or_else(|| {
            let top = self.draw_top(overview, layout, window, cx);
            let column = self.draw_column(overview, layout, cx);
            Around {
                top: height_at(measured.width, top, window, cx),
                column: column.map_or(Pixels::ZERO, |(_, column)| {
                    height_at(measured.width, column, window, cx)
                }),
            }
        });
        let remarks_changed = self.measure_remarks(measured, layout.text, window, cx);
        if known.is_some() && !remarks_changed {
            return;
        }
        if let Some(overview) = self.overview_mut() {
            overview.around = Some((from, around));
            let end = (overview.conversation).place(around.top, cx.density(), window);
            let end = end + PADDING_BOTTOM.to_pixels(window.rem_size());
            overview.height = Some(end.max(around.column));
        }
        self.measured = None;
    }

    fn updated(&self, pull: &PullRequestSummary, cx: &Context<Self>) -> SharedString {
        let ago = ago(self.projects.read(cx).now(), pull.updated);
        format!("updated {ago}").into()
    }

    fn turn_section(&mut self, section: usize, cx: &mut Context<Self>) {
        if let Some(overview) = self.overview_mut() {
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
        let Some((overview, height)) = self.overview().zip(self.overview_height()) else {
            return Vec::new();
        };
        if scrolled >= height {
            return Vec::new();
        }
        let layout = Layout::new(page.width, window);
        let shown = (scrolled, scrolled + page.height);
        let remarks = self.remarks_between(&overview.conversation, shown, layout.text, cx);
        let remarks = remarks.into_iter().map(|(top, card)| {
            let place = div().absolute().left(PADDING_X).top(top).w(layout.text);
            place.child(as_text(card, cx))
        });
        let around = overview.around.as_ref().map(|(_, around)| *around);
        let top = around.filter(|around| around.top > scrolled).map(|_| {
            let place = div().absolute().top_0().left_0().right_0();
            place.child(self.draw_top(overview, layout, window, cx))
        });
        let column = around.zip(self.draw_column(overview, layout, cx));
        let column = column.map(|(around, (left, column))| {
            let bar = step_bar::room(window.density(cx)).to_pixels(window.rem_size());
            let top = column_top(scrolled, page.height - bar, around.column, height);
            div().absolute().left(left).top(top).child(column)
        });
        top.into_iter().chain(column).chain(remarks).collect()
    }

    /// Everything over the remarks.
    fn draw_top(
        &self,
        overview: &Overview,
        layout: Layout,
        window: &Window,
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
            .child(self.about(
                pull,
                layout.text < ONE_LINE.to_pixels(window.rem_size()),
                cx,
            ));
        let top = div()
            .flex()
            .flex_col()
            .gap_4()
            .w(layout.text)
            .child(heading);
        let top = match overview.known.full() {
            None => top.children(self.instead_of_opened(is_narrow(window), cx)),
            Some(full) => {
                let facts = layout.column.is_none();
                let facts = facts.then(|| self.facts_under_title(overview, full, cx));
                self.draw_said(top.children(facts), overview, layout.text, cx)
            }
        };
        as_text(div().w_full().px(PADDING_X).pt(dp(22.)).child(top), cx)
    }

    /// What goes beside the text and the remarks, and where. `None` until it's opened, or where
    /// there's no room for it.
    fn draw_column(
        &self,
        overview: &Overview,
        layout: Layout,
        cx: &Context<Self>,
    ) -> Option<(Pixels, Div)> {
        let (left, full) = layout.column.zip(overview.known.full())?;
        Some((left, as_text(self.facts_beside(overview, full, cx), cx)))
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
                    .images(overview.description.images.clone())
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
    fn about(&self, pull: &PullRequestSummary, wraps: bool, cx: &Context<Self>) -> Div {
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
        let on_forge = IconButton::new("open-on-forge", IconName::Globe)
            .size(dp(20.))
            .color(|colors| colors.accent_fg)
            .tooltip("Open on GitHub")
            .on_click(move |_, cx| cx.open_url(&url));
        div()
            .flex()
            .when(wraps, |about| about.flex_wrap())
            .items_center()
            .whitespace_nowrap()
            .gap_x(dp(14.))
            .gap_y(dp(6.))
            .typeset(cx.density().small)
            .text_color(colors.text_muted)
            .child(
                part()
                    .flex_none()
                    .child(Avatar::new(pull.author.clone()).small())
                    .child(
                        div()
                            .debug_selector(|| "author".into())
                            .child(pull.author.clone()),
                    ),
            )
            .child(
                part()
                    .debug_selector(|| "branches".into())
                    .max_w_full()
                    .child(icon(IconName::GitBranch).color(colors.text_muted))
                    .child(branch(&pull.head))
                    .child(icon(IconName::ArrowRight).color(colors.text_faint))
                    // A long name for the other gives way to it.
                    .child(branch(&pull.base).flex_none().max_w_1_2()),
            )
            .child(DiffStat::new(pull.added, pull.removed))
            // Together, so the globe doesn't go on a line alone.
            .child(
                part()
                    .flex_none()
                    .gap(dp(14.))
                    .child(self.updated(pull, cx))
                    .child(on_forge),
            )
    }

    /// Goes back to the top of the page.
    pub(super) fn go_to_overview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.read_overview(cx);
        self.glide(Pixels::ZERO, window, cx);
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

/// How the overview shares out the width of a page.
#[derive(Clone, Copy)]
struct Layout {
    text: Pixels,
    /// Where the column beside the text starts.
    column: Option<Pixels>,
}

impl Layout {
    fn new(page: Pixels, window: &Window) -> Self {
        let rem = window.rem_size();
        let around = (PADDING_X * 2.).to_pixels(rem);
        let two = page >= TWO_COLUMNS.to_pixels(rem);
        let beside = match two {
            true => COLUMN.to_pixels(rem),
            false => Pixels::ZERO,
        };
        let text = (page - around - beside).min(WIDEST.to_pixels(rem));
        Self {
            text,
            column: two.then_some(text + around),
        }
    }
}

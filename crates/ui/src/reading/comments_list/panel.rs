//! Draws the list of comments over the page: the bar at its top, the prompt they'd be copied as,
//! and the buttons under it.

use components::{
    Button, ButtonStyle, Checkbox, IconName, SegmentedControl, SmoothScroll, Ticked, Tone,
};
use gpui::{AnyElement, Context, Div, Pixels, SharedString, Window, div, prelude::*};
use theme::{ActiveTheme, Dp, HAIRLINE, Shadow, Typeset, dp};

use super::{super::ReadingView, Copying};
use crate::{view_callback, view_callback_with};

const WIDTH: Dp = dp(560.);
/// What's left of the page beside it at least.
const MARGIN: Dp = dp(8.);
const TALLEST: Dp = dp(440.);
/// How much of the page's height it may cover.
const MOST: f32 = 0.62;
const TOP_BAR: Dp = dp(46.);
const FOOTER: Dp = dp(48.);

impl ReadingView {
    /// How wide the list is inside its border.
    pub(super) fn comments_width(&self, window: &Window) -> Option<Pixels> {
        let rem = window.rem_size();
        let page = self.bounds.get()?.size.width - (MARGIN * 2.).to_pixels(rem);
        let width = WIDTH.to_pixels(rem).min(page.max(Pixels::ZERO));
        Some(width - HAIRLINE * 2.)
    }

    pub(in crate::reading) fn comments_panel(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let page = self.bounds.get().filter(|_| self.comment_list.is_open())?;
        let rem = window.rem_size();
        let items = self.items();
        let density = cx.density().clone();
        let geometry = self.comment_list.heights(&items, &density, rem);
        let empty = items.is_empty();
        let tallest = TALLEST.to_pixels(rem).min(page.size.height * MOST);
        let bars = TOP_BAR + if empty { dp(2.) } else { FOOTER + dp(2.) };
        let height = match self.comment_list.prompt_open && !empty {
            true => tallest,
            false => (geometry.height() + bars.to_pixels(rem)).min(tallest),
        };
        let body = match (empty, self.comment_list.prompt_open) {
            (true, _) => self.no_comments(cx).into_any_element(),
            (false, true) => self.prompt_preview(cx).into_any_element(),
            (false, false) => self
                .comment_rows_list(&items, &geometry, window, cx)
                .into_any_element(),
        };
        let theme = cx.theme();
        let colors = &theme.colors;
        let panel = div()
            .debug_selector(|| "comments".into())
            .absolute()
            .top_1()
            .right_2()
            .flex()
            .flex_col()
            .w(WIDTH)
            .max_w((page.size.width - (MARGIN * 2.).to_pixels(rem)).max(Pixels::ZERO))
            .when(!empty, |panel| panel.h(height))
            .overflow_hidden()
            .rounded(density.radius_lg)
            .border_1()
            .border_color(colors.control_outline)
            .bg(colors.surface_app)
            .shadow(Shadow::Medium.layers(cx))
            .typeset(density.body)
            .text_color(colors.text)
            .whitespace_nowrap()
            .occlude()
            .child(self.comments_bar(empty, cx))
            .child(body)
            .children((!empty).then(|| self.comments_footer(cx)));
        Some(panel.into_any_element())
    }

    /// The top of the list: a tick for all of them, and the switch between yours and everyone's.
    fn comments_bar(&self, empty: bool, cx: &Context<Self>) -> Div {
        let colors = &cx.theme().colors;
        let unsent = self.comments.unsent().count();
        let included = self.included().len();
        let whole = self
            .listed()
            .iter()
            .all(|comment| comment.included || comment.thread.resolved);
        let ticked = match (included, whole) {
            (0, _) => Ticked::None,
            (_, true) => Ticked::All,
            (_, false) => Ticked::Some,
        };
        let which = match self.subject.number() {
            Some(number) => {
                let sent = self.comments.unresolved().count();
                let options = [format!("Not sent {unsent}"), format!("On #{number} {sent}")];
                SegmentedControl::new(
                    "whose-comments",
                    options,
                    usize::from(self.comment_list.sent),
                )
                .compact()
                .on_select(view_callback_with(cx, |this: &mut Self, which, _, cx| {
                    this.comment_list.person = None;
                    this.open_comments(which == 1, cx);
                }))
                .into_any_element()
            }
            None => div()
                .text_color(colors.text_strong)
                .child(match unsent {
                    1 => "1 comment".to_string(),
                    count => format!("{count} comments"),
                })
                .into_any_element(),
        };
        let person = self.comment_list.person.clone().map(|person| {
            Button::new("only-person", person)
                .style(ButtonStyle::Quiet)
                .icon(IconName::X)
                .small()
                .on_click(view_callback(cx, |this: &mut Self, _, cx| {
                    this.comment_list.person = None;
                    cx.notify();
                }))
        });
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(dp(10.))
            .h(TOP_BAR)
            // In line with the ticks of the rows under it.
            .pl(dp(18.))
            .pr_3()
            .border_b_1()
            .border_color(colors.control_outline)
            .bg(colors.surface_panel)
            .children((!empty).then(|| {
                Checkbox::new("include-all", ticked)
                    .on_click(view_callback(cx, |this: &mut Self, _, cx| {
                        this.include_all(cx)
                    }))
            }))
            .child(which)
            .children(person)
    }

    fn no_comments(&self, cx: &Context<Self>) -> Div {
        let colors = &cx.theme().colors;
        let text = match self.lists_sent() {
            true => "No comments to address",
            false => "Click a line's number to comment on it, or drag for several lines",
        };
        div()
            .px(dp(18.))
            .py_4()
            .whitespace_normal()
            .text_color(colors.text_muted)
            .child(text)
    }

    /// The buttons under the list.
    fn comments_footer(&self, cx: &Context<Self>) -> Div {
        let colors = &cx.theme().colors;
        let count = self.included().len();
        let copy = format!("Copy {count} as prompt");
        let copy = (self.copy_button(Copying::Included, copy, cx)).disabled(count == 0);
        let sends = self.subject.number().filter(|_| !self.lists_sent());
        let buttons = match sends {
            Some(number) => [
                Button::new("send-comments", format!("Send {count} to #{number}"))
                    .style(ButtonStyle::Primary)
                    .disabled(count == 0)
                    .on_click(view_callback(cx, |this: &mut Self, _, cx| this.send(cx))),
                copy,
            ],
            None => [
                copy.style(ButtonStyle::Primary),
                Button::new("open-in-chat", "Open in chat").disabled(true),
            ],
        };
        let open = self.comment_list.prompt_open;
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .h(FOOTER)
            .px_3()
            .border_t_1()
            .border_color(colors.control_outline)
            .bg(colors.surface_panel)
            .children(buttons)
            .child(div().flex_1())
            .child(
                Button::new(
                    "show-prompt",
                    if open { "Hide prompt" } else { "Show prompt" },
                )
                .on_click(view_callback(cx, |this: &mut Self, _, cx| {
                    this.show_prompt(cx)
                })),
            )
    }

    /// Copies comments for an agent, and says so for a moment.
    pub(super) fn copy_button(
        &self,
        what: Copying,
        label: impl Into<SharedString>,
        cx: &Context<Self>,
    ) -> Button {
        let copied = self.comment_list.copied.as_ref();
        let (label, tone) = match copied.is_some_and(|(copied, _)| *copied == what) {
            true => ("Copied".into(), Tone::Success),
            false => (label.into(), Tone::Neutral),
        };
        let id = match what {
            Copying::Included => "copy-comments",
            Copying::Open => "copy-comment",
        };
        Button::new(id, label)
            .outcome(tone)
            .on_click(view_callback(cx, move |this: &mut Self, _, cx| {
                this.copy(what, cx)
            }))
    }

    fn prompt_preview(&mut self, cx: &mut Context<Self>) -> Div {
        let included = self.included();
        let text = match included.is_empty() {
            true => "Nothing ticked".to_string(),
            false => self.prompt_for(&included, cx),
        };
        let scroll = self
            .comment_list
            .prompt_scroll
            .get_or_insert_with(SmoothScroll::new)
            .clone();
        let theme = cx.theme();
        let text = div()
            .px_3p5()
            .py_2p5()
            .font_family(theme.fonts.code.clone())
            .typeset(cx.density().code)
            .whitespace_normal()
            .child(text);
        div().flex_1().min_h_0().child(
            scroll
                .scrolls(div().id("prompt"), cx)
                .size_full()
                .child(text),
        )
    }
}

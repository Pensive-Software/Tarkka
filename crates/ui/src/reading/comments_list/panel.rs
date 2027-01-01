//! Draws the list of comments over the page, and the prompt they'd be copied as.

use components::{
    Button, ButtonRow, ButtonStyle, Checkbox, FadeText, SegmentedControl, Ticked, Tone, height_at,
};
use gpui::{AnyElement, Context, Div, Pixels, SharedString, Window, div, prelude::*};
use theme::{ActiveTheme, Dp, HAIRLINE, Shadow, Typeset, dp};

use super::{
    super::{
        ReadingView,
        comments::{Comment, Status},
        saving::Saving,
    },
    Copying,
};
use crate::{view_callback, view_callback_with};

const WIDTH: Dp = dp(560.);
/// At least this much of the page shows beside it.
const MARGIN: Dp = dp(8.);
const TALLEST: Dp = dp(440.);
/// How much of the page's height it may cover, and how much where it's as wide as the page, so
/// there's no code beside it to keep in view.
const MOST: f32 = 0.62;
const MOST_NARROW: f32 = 0.8;
/// The height that a whole reply box needs.
const REPLY_ROOM: Dp = dp(150.);
const TOP_BAR: Dp = dp(46.);
const FOOTER: Dp = dp(48.);
const FOOTER_PADDING: Dp = dp(12.);

impl ReadingView {
    /// Measured inside the list's border.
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
        let tallest = |most| TALLEST.to_pixels(rem).min(page.size.height * most);
        let most = match self.is_narrow(window) {
            true => MOST_NARROW,
            false => MOST,
        };
        let inside = self.comments_width(window)?;
        let footer = match empty {
            true => Pixels::ZERO,
            false => height_at(inside, self.comments_footer(inside, window, cx), window, cx),
        };
        let top_bar = (TOP_BAR + dp(2.)).to_pixels(rem);
        let left = tallest(most) - top_bar - footer;
        // Where a whole reply box wouldn't fit, the list grows, leaves out its footer, and lets the
        // file's title scroll away.
        let only_reply = self.shows_reply_box_in_list() && left < REPLY_ROOM.to_pixels(rem);
        let (tallest, bars) = match only_reply {
            true => (tallest(MOST_NARROW), top_bar),
            false => (tallest(most), top_bar + footer),
        };
        let height = match self.comment_list.prompt_open && !empty {
            true => tallest,
            false => (geometry.height() + bars).min(tallest),
        };
        let body = match (empty, self.comment_list.prompt_open) {
            (true, _) => self.no_comments(cx).into_any_element(),
            (false, true) => self.prompt_preview(cx).into_any_element(),
            (false, false) => self
                .comment_rows_list(&items, &geometry, !only_reply, window, cx)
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
            // Without the footer, the last row would stick out of the panel's round corners.
            .when(only_reply, |panel| panel.pb_1())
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
            .on_mouse_down_out(cx.listener(Self::press_outside))
            .child(self.comments_bar(empty, cx))
            .child(body)
            .children((!empty && !only_reply).then(|| self.comments_footer(inside, window, cx)));
        Some(panel.into_any_element())
    }

    /// Has a tick for all of the comments, and the switch between yours and everyone's.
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
        let which = match self.overview() {
            Some(overview) => {
                let number = overview.known.pull().number;
                let sent = self.comments.unresolved().count();
                let options = [format!("Not sent {unsent}"), format!("On #{number} {sent}")];
                SegmentedControl::new("whose-comments", options, self.comment_list.lists as usize)
                    .compact()
                    .on_select(view_callback_with(cx, |this: &mut Self, which, _, cx| {
                        let status = match which {
                            0 => Status::Unsent,
                            _ => Status::OnForge,
                        };
                        this.open_comments(status, cx);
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
            .children(self.only_here().filter(|_| !empty).map(|words| {
                div()
                    .min_w_0()
                    .ml_auto()
                    .typeset(cx.density().small)
                    .text_color(colors.text_faint)
                    .child(FadeText::new(words, |colors| colors.surface_panel))
            }))
    }

    /// Says which of the comments listed go when the app quits, if any do.
    fn only_here(&self) -> Option<SharedString> {
        if !self.is_kept() || self.lists_sent() {
            return None;
        }
        if !self.is_pull_request() {
            return Some("Kept until you quit".into());
        }
        let failed = |comment: &&Comment| matches!(&comment.saving, Saving::Failed(failed) if !failed.deleting);
        let count = self.comments.unsent().filter(failed).count();
        (count > 0).then(|| format!("{count} not saved, kept until you quit").into())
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

    /// `width` is the list's.
    fn comments_footer(&self, width: Pixels, window: &Window, cx: &Context<Self>) -> Div {
        let width = width - (FOOTER_PADDING * 2.).to_pixels(window.rem_size());
        let theme = cx.theme();
        let colors = &theme.colors;
        let count = self.included().len();
        let copy = self.copy_button(Copying::Included, self.copy_label(count), cx);
        let buttons = [
            copy.disabled(count == 0).style(ButtonStyle::Primary),
            Button::new("open-in-chat", "Open in chat").disabled(true),
        ];
        let show = match self.comment_list.prompt_open {
            true => "Hide prompt",
            false => "Show prompt",
        };
        let show = Button::new("show-prompt", show)
            .on_click(view_callback(cx, |this: &mut Self, _, cx| {
                this.show_prompt(cx)
            }));
        div()
            .flex()
            .flex_none()
            .items_center()
            .min_h(FOOTER)
            .px(FOOTER_PADDING)
            .py_2()
            .border_t_1()
            .border_color(colors.control_outline)
            .bg(colors.surface_panel)
            .font_family(theme.fonts.ui.clone())
            .child(ButtonRow::new(width, buttons, [show]))
    }

    /// Says that it copied for a moment.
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
            .on_click(view_callback(cx, move |this: &mut Self, window, cx| {
                this.copy(what, window, cx)
            }))
    }

    fn prompt_preview(&mut self, cx: &mut Context<Self>) -> Div {
        let included = self.included();
        let text = match included.is_empty() {
            true => "Nothing ticked".to_string(),
            false => self.prompt_for(&included),
        };
        let scroll = self.comment_list.prompt_scroll();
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

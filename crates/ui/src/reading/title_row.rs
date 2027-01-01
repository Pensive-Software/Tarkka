//! The row over the page: the way back to where it was opened from, the list of files while that's
//! folded, what's being read, and the ways to every comment and to the review.

use components::{BackButton, Button, ButtonStyle, FadeText, IconName};
use gpui::{Context, Div, IntoElement, Window, div, prelude::*};
use theme::{ActiveTheme, Dp, Typeset, dp};

use super::{Dismiss, ReadingEvent, ReadingView, noted_bounds};
use crate::{shortcut::shortcut, view_callback};

/// Room for a pull request's number, which stays when its title has none.
const NUMBER: Dp = dp(36.);

impl ReadingView {
    /// Only the number while the overview is read, which has the rest.
    fn title(&self) -> String {
        match self.overview() {
            Some(overview) if overview.being_read => format!("#{}", overview.known.pull().number),
            _ => self.subject.title(),
        }
    }

    pub(super) fn title_row(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let colors = &cx.theme().colors;
        let density = cx.density();
        let folds = self.folds_list(window);
        let comments = (!self.files.is_empty() || self.waiting() > 0).then(|| {
            let button = Button::new("comments", "")
                .style(ButtonStyle::Bare)
                .icon(IconName::MessageSquare)
                .icon_color(|colors| colors.text_muted)
                .count(Some(self.waiting()))
                .tooltip("Comments", None)
                .on_click(view_callback(cx, |this: &mut Self, window, cx| {
                    this.close_list_over_page(window, cx);
                    this.toggle_comments(window, cx)
                }));
            let bounds = noted_bounds(&self.comment_list.button);
            div().relative().child(bounds).child(button)
        });
        if comments.is_none() {
            self.comment_list.button.set(None);
        }
        let blame = self.blame_button(cx).map(IntoElement::into_any_element);
        let comments = comments.map(IntoElement::into_any_element);
        let review = self.review_button(window, cx);
        let review = review.map(IntoElement::into_any_element);
        let buttons: Vec<_> = [blame, comments, review].into_iter().flatten().collect();
        let about = (!buttons.is_empty()).then(|| {
            let about = div().flex().flex_none().items_center().gap_2().ml_auto();
            self.arriving(about.children(buttons), "about-arriving")
        });
        let back = self.came_from.clone().map(|place| {
            // The key makes room for the button that opens the list.
            let closed = self.closes_next(window, cx).is_some() || folds;
            BackButton::new("way-back", place)
                .keys(shortcut(&Dismiss, cx), closed)
                .on_click(view_callback(cx, |_: &mut Self, _, cx| {
                    cx.emit(ReadingEvent::Left)
                }))
        });
        div()
            .flex()
            .flex_none()
            .items_center()
            .map(|row| match folds {
                true => row.gap_2(),
                false => row.gap_3(),
            })
            .h(density.row_height + dp(10.))
            .map(|row| match back.is_some() {
                true => row.pl(dp(6.)).border_b_1(),
                false => row.pl(density.row_padding),
            })
            .border_color(colors.border_subtle)
            .pr_2()
            .typeset(density.body)
            .text_color(colors.text_muted)
            .children(back)
            .children(self.list_button(window, cx))
            .child(
                // Takes what room the way back leaves it.
                div()
                    .flex_1()
                    .min_w_0()
                    .when(self.is_pull_request(), |title| title.min_w(NUMBER))
                    .child(FadeText::new(self.title(), |colors| colors.surface_app)),
            )
            .children(self.new_commits_notice(cx).filter(|_| !folds))
            .children(about)
    }

    /// The notice of new commits, in a row of its own where the window is too narrow to have it in the
    /// title row. The forms have the same notice and need the height, so the row makes way for them.
    pub(super) fn under_title(&self, window: &Window, cx: &Context<Self>) -> Option<Div> {
        let shows = self.folds_list(window) && !self.is_reviewing() && !self.is_merge_open();
        let notice = self.new_commits_notice(cx).filter(|_| shows)?;
        let density = cx.density();
        let row = div()
            .flex()
            .flex_none()
            .items_center()
            .h(density.row_height + dp(6.))
            .px(density.row_padding)
            .border_b_1()
            .border_color(cx.theme().colors.border_subtle)
            .child(notice);
        Some(row)
    }
}

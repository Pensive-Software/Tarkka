//! What decides whether a pull request can go on: where it stands, its checks and its reviewers.
//! They're beside the overview's text, or under the title where there's no room for that.

use components::{Avatar, FadeText, ReviewMark, text_tooltip};
use gpui::{AnyElement, App, Context, Div, Pixels, SharedString, Stateful, div, prelude::*};
use model::PullRequest;
use theme::{ActiveTheme, Dp, HAIRLINE, Typeset, dp};

use super::{ReadingView, overview::Overview};
use crate::review_mark::mark;

pub(super) const ROW: Dp = dp(28.);
/// The column beside the text, with the space around it.
pub(super) const COLUMN: Dp = dp(256.);

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Place {
    Beside,
    UnderTitle,
}

/// Someone who reviewed it or was asked to.
struct Person {
    login: SharedString,
    mark: ReviewMark,
    is_me: bool,
}

impl Person {
    fn new(login: &SharedString, mark: ReviewMark, full: &PullRequest) -> Self {
        Self {
            login: login.clone(),
            mark,
            is_me: *login == full.me,
        }
    }

    fn picture(&self) -> Avatar {
        Avatar::new(self.login.clone()).small()
    }

    fn name(&self) -> SharedString {
        match self.is_me {
            true => "you".into(),
            false => self.login.clone(),
        }
    }

    fn faded_name(&self) -> FadeText {
        FadeText::new(self.name(), |colors| colors.surface_app)
    }

    fn mark(&self, cx: &App) -> Stateful<Div> {
        let mark = self.mark;
        div()
            .id(SharedString::from(format!("{mark:?}-{}", self.login)))
            .debug_selector(|| format!("{mark:?}:{}", self.name()))
            .flex_none()
            .tooltip(text_tooltip(mark.name().into()))
            .child(mark.icon(&cx.theme().colors))
    }
}

fn reviewed(full: &PullRequest) -> Vec<Person> {
    let reviews = full.pull.reviews.iter();
    let people = reviews.map(|review| Person::new(&review.by, mark(review.verdict), full));
    people.collect()
}

fn requested(full: &PullRequest) -> Vec<Person> {
    // The forge may name only the person's team.
    let through_team = full.pull.wants_you && !full.waiting_on.contains(&full.me);
    let asked = through_team.then_some(&full.me).into_iter();
    let mut people: Vec<_> = (asked.chain(&full.waiting_on))
        .map(|who| Person::new(who, ReviewMark::Requested, full))
        .collect();
    people.sort_by_key(|person| !person.is_me);
    people
}

fn no_reviews(cx: &App) -> Div {
    let text = div().text_color(cx.theme().colors.text_muted);
    text.child("No reviews yet")
}

fn group(name: &'static str, rows: impl IntoIterator<Item = AnyElement>, cx: &App) -> Div {
    let name = div()
        .pb(dp(5.))
        .typeset(cx.density().small)
        .text_color(cx.theme().colors.text_faint)
        .child(name);
    div().child(name).children(rows)
}

fn people(name: &'static str, people: &[Person], cx: &App) -> Option<Div> {
    let rows = people.iter().map(|person| {
        div()
            .flex()
            .items_center()
            .gap_2()
            .h(ROW)
            .child(person.picture())
            .child(div().flex_1().min_w_0().child(person.faded_name()))
            .child(person.mark(cx))
            .into_any_element()
    });
    (!people.is_empty()).then(|| group(name, rows, cx))
}

impl ReadingView {
    pub(super) fn facts_beside(
        &self,
        overview: &Overview,
        full: &PullRequest,
        cx: &Context<Self>,
    ) -> Div {
        let checks = self.checks_line(&overview.checks, full, cx).map(|line| {
            let listed = self.check_rows(&overview.checks, full, Place::Beside, cx);
            let rows = [line.into_any_element()].into_iter().chain(listed);
            group("Checks", rows, cx)
        });
        let (reviewed, requested) = (reviewed(full), requested(full));
        let nobody = reviewed.is_empty() && requested.is_empty();
        let nobody = nobody.then(|| group("Reviewed", [no_reviews(cx).into_any_element()], cx));
        div()
            .debug_selector(|| "facts-beside".into())
            .flex()
            .flex_col()
            .gap(dp(22.))
            .w(COLUMN)
            .pt(dp(24.))
            .pb(dp(24.))
            .pl(dp(12.))
            .pr(dp(24.))
            .child(self.standing_beside(full, cx))
            .children(checks)
            .children(people("Reviewed", &reviewed, cx))
            .children(people("Requested", &requested, cx))
            .children(nobody)
    }

    pub(super) fn facts_under_title(
        &self,
        overview: &Overview,
        full: &PullRequest,
        cx: &Context<Self>,
    ) -> Div {
        let everyone: Vec<_> = reviewed(full).into_iter().chain(requested(full)).collect();
        let nobody = everyone.is_empty().then(|| no_reviews(cx));
        let everyone = everyone.iter().map(|person| {
            div()
                .flex()
                .max_w_full()
                .items_center()
                .gap(dp(7.))
                .child(person.picture())
                .child(div().min_w_0().child(person.faded_name()))
                .child(person.mark(cx))
        });
        let line = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(dp(18.))
            .gap_y(dp(2.))
            .children(self.checks_line(&overview.checks, full, cx))
            .children(everyone)
            .children(nobody);
        let listed = self.check_rows(&overview.checks, full, Place::UnderTitle, cx);
        // Apart from the people, who can be on the line right above.
        let listed = (!listed.is_empty()).then(|| div().mt(dp(10.)).children(listed));
        div()
            .debug_selector(|| "facts-under-title".into())
            .child(self.standing_under_title(full, cx))
            .child(line.mt(dp(6.)))
            .children(listed)
            .child(
                div()
                    .mt(dp(12.))
                    .h(HAIRLINE)
                    .bg(cx.theme().colors.border_subtle),
            )
    }
}

/// How far down the page a column `height` tall starts, so that it stays in sight on a screen
/// `shown` tall while the overview scrolls by, and leaves with the end of it. One that's taller than
/// the screen scrolls until its own end shows.
pub(super) fn column_top(
    scrolled: Pixels,
    shown: Pixels,
    height: Pixels,
    overview: Pixels,
) -> Pixels {
    let past = (height - shown).max(Pixels::ZERO);
    let last = (overview - height).max(Pixels::ZERO);
    (scrolled - past).clamp(Pixels::ZERO, last)
}

#[cfg(test)]
mod tests;

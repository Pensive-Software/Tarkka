//! One pull request's row.

use std::ops::Range;

use components::{
    Avatar, FadeText, Icon, IconName, LabelPill, ReviewMark, Reviewer, ReviewsCard, Spinner,
    StatusMark, Tooltip, fade_cut,
};
use gpui::{
    Context, Div, ElementId, FontWeight, HighlightStyle, SharedString, Stateful, StyledText, div,
    prelude::*,
};
use model::{PullRequest, Verdict};
use theme::{
    ActiveTheme, ColorRole, Density, DensityPreset, Dp, IconSize, ThemeColors, Typeset, dp,
    program_color,
};

use super::{
    columns::{Column, FILE},
    hover::{Spot, placed},
    page::Page,
};
use crate::age::age;

/// The narrowest a row's picture and title get together. In a narrower page the last columns run
/// off its edge.
pub(super) const NARROWEST_TITLE: Dp = dp(170.);

/// A row, by its group on the page and its pull request's number, which can be in two groups.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct RowId {
    pub group: usize,
    pub number: usize,
}

impl RowId {
    fn element(self) -> ElementId {
        // The web build's `usize` is too narrow to hold both.
        let id = (self.group as u64) << 32 | self.number as u64;
        ElementId::NamedInteger("pull".into(), id)
    }
}

/// A cell `width` wide, with a line before it.
pub(super) fn cell(width: Dp, cx: &Context<Page>) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap_1p5()
        .h_full()
        .w(width)
        .px(dp(10.))
        .border_l_1()
        .border_color(cx.theme().colors.border_subtle)
        .whitespace_nowrap()
}

/// `1.3k` for 1,345, so the counts stay as wide as each other.
fn short(count: usize) -> String {
    match count {
        0..1000 => count.to_string(),
        1000..9950 => {
            let tenths = (count + 50) / 100;
            match tenths % 10 {
                0 => format!("{}k", tenths / 10),
                tenth => format!("{}.{tenth}k", tenths / 10),
            }
        }
        _ => format!("{}k", (count + 500) / 1000),
    }
}

/// How many bytes of `title` say what area it's in, such as `Trains:`.
fn area(title: &str) -> usize {
    match title.split_once(": ") {
        Some((area, _)) if area.len() <= 24 => area.len() + 1,
        _ => 0,
    }
}

type Colored = (Range<usize>, HighlightStyle);

/// `colors` with `marks` in place of them where they overlap, both in order. GPUI's own
/// `combine_highlights` lets either of two colors win.
fn marked(colors: impl IntoIterator<Item = Colored>, marks: Vec<Colored>) -> Vec<Colored> {
    let mut shown = marks.clone();
    for (range, color) in colors {
        let mut start = range.start;
        for (mark, _) in &marks {
            shown.push((start..mark.start.clamp(start, range.end), color));
            start = mark.end.clamp(start, range.end);
        }
        shown.push((start..range.end, color));
    }
    shown.retain(|(range, _)| !range.is_empty());
    shown.sort_by_key(|(range, _)| range.start);
    shown
}

fn mark(verdict: Verdict) -> ReviewMark {
    match verdict {
        Verdict::Approved => ReviewMark::Approved,
        Verdict::ChangesRequested => ReviewMark::ChangesRequested,
        Verdict::Commented => ReviewMark::Commented,
        Verdict::Dismissed => ReviewMark::Dismissed,
    }
}

/// Whether a row's author and labels go under its title. Dense keeps to one, for more rows.
pub(super) fn has_two_lines(density: &Density) -> bool {
    density.preset == DensityPreset::Calm
}

/// A row's fill, which its title fades into.
fn fill(striped: bool, hovered: bool) -> ColorRole {
    match (hovered, striped) {
        (true, _) => |colors| colors.surface_hover,
        (false, true) => |colors| colors.surface_panel,
        (false, false) => |colors| colors.surface_app,
    }
}

impl Page {
    /// How tall every row is.
    pub(super) fn row_height(cx: &Context<Self>) -> Dp {
        let density = cx.density();
        match has_two_lines(density) {
            true => density.body.line_height + density.small.line_height + dp(22.),
            false => density.row_height + dp(2.),
        }
    }

    pub(super) fn row(
        &self,
        id: RowId,
        striped: bool,
        pull: &PullRequest,
        file: Option<SharedString>,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let theme = cx.theme();
        let colors = &theme.colors;
        let background = fill(striped, self.hovered_row == Some(id));
        let updated = age(self.now(cx), pull.updated);
        let two_lines = has_two_lines(cx.density());
        let first = div()
            .flex()
            .flex_1()
            .min_w(NARROWEST_TITLE)
            .h_full()
            .items_center()
            .child(self.state(id, pull, background, cx))
            .map(|first| match two_lines {
                true => first.child(self.two_lines(pull, background, cx)),
                false => first
                    .child(self.picture(id, pull, cx))
                    .child(self.one_line(id, pull, background, cx)),
            });
        let row = div()
            .id(id.element())
            .debug_selector(|| format!("pull:{}", pull.number))
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .w_full()
            .h(Self::row_height(cx))
            // A page too narrow for every column cuts the last ones off at the table's edge.
            .overflow_hidden()
            .pl_6()
            .bg(background(colors))
            .on_hover(cx.listener(move |page, hovered: &bool, _, cx| {
                if *hovered {
                    page.hovered_row = Some(id);
                } else if page.hovered_row == Some(id) {
                    page.hovered_row = None;
                }
                cx.notify();
            }))
            .children(self.unread(id, cx))
            .child(first);
        let row = match file {
            None => row
                .child(self.checks(pull, cx))
                .child(self.reviews(id, pull, cx)),
            Some(file) => row.child(
                numbers(cell(FILE, cx), cx)
                    .text_color(colors.text_muted)
                    .overflow_hidden()
                    .child(file),
            ),
        };
        row.child(self.lines(id, pull, cx)).child(
            self.number_cell(Column::Updated, cx)
                .text_color(colors.text_muted)
                .child(updated),
        )
    }

    fn number_cell(&self, column: Column, cx: &Context<Self>) -> Div {
        numbers(cell(self.columns.width(column), cx), cx)
    }

    /// The author's picture, which says their name under the pointer.
    fn picture(&self, id: RowId, pull: &PullRequest, cx: &Context<Self>) -> Stateful<Div> {
        let picture = div()
            .id("author")
            .relative()
            .flex_none()
            .mr(dp(10.))
            .child(Avatar::new(pull.author.clone()));
        self.tipped(picture, Spot::Author(id), pull.author.clone(), cx)
    }

    /// Where what's searched for is in `text`.
    fn found(&self, text: &str, cx: &Context<Self>) -> impl Iterator<Item = Colored> + use<> {
        let filter = self.finder.read(cx).filter();
        let found = filter.map(|filter| filter.found_in(text));
        let mark = HighlightStyle::color(cx.theme().colors.accent_fg);
        (found.unwrap_or_default().into_iter()).map(move |range| (range, mark))
    }

    /// The dot on one with commits the person hasn't read.
    fn unread(&self, id: RowId, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let finder = self.finder.read(cx);
        let unread = finder.pulls()?.unread.contains(&id.number);
        let dot = div()
            .id("unread")
            .absolute()
            .left_0()
            .flex()
            .items_center()
            .justify_center()
            .w_6()
            .h_full()
            .child(StatusMark::Dot(|colors| colors.accent_fg));
        unread.then(|| self.tipped(dot, Spot::Unread(id), "New commits since you read it", cx))
    }

    /// The title, dimmed on a draft, with its area dimmer.
    fn shown_title(
        &self,
        pull: &PullRequest,
        background: ColorRole,
        cx: &Context<Self>,
    ) -> FadeText {
        let colors = &cx.theme().colors;
        let (title, dimmer) = match pull.draft {
            true => (Some(colors.text_muted), colors.text_faint),
            false => (None, colors.text_muted),
        };
        let area = area(&pull.title);
        let title = title.map(|color| (area..pull.title.len(), HighlightStyle::color(color)));
        let muted = [(0..area, HighlightStyle::color(dimmer))];
        let muted = muted.into_iter().chain(title);
        FadeText::new(pull.title.clone(), background)
            .highlights(marked(muted, self.found(&pull.title, cx).collect()))
    }

    /// The title, over who opened it and its labels.
    fn two_lines(&self, pull: &PullRequest, background: ColorRole, cx: &Context<Self>) -> Div {
        let colors = &cx.theme().colors;
        let density = cx.density();
        let line = || div().flex().items_center().min_w_0();
        let title = line()
            .debug_selector(|| format!("title:{}", pull.number))
            .typeset(density.body)
            .text_color(colors.text_strong)
            .child(self.shown_title(pull, background, cx));
        let author = line()
            .gap_1p5()
            .child(Avatar::new(pull.author.clone()).small())
            .child(
                StyledText::new(pull.author.clone()).with_highlights(self.found(&pull.author, cx)),
            );
        let about = line().overflow_hidden().child(
            line()
                .relative()
                .flex_none()
                .gap_2()
                .whitespace_nowrap()
                .typeset(density.small)
                .text_color(colors.text_muted)
                .child(author)
                .children(pills(pull).map(LabelPill::small))
                .child(fade_cut(background, cx)),
        );
        div()
            .flex()
            .flex_col()
            .flex_1()
            .gap(dp(3.))
            .min_w_0()
            .pr_3()
            .child(title.h(density.body.line_height))
            .child(about.h(density.small.line_height))
    }

    /// The title alone, with its labels under the pointer.
    fn one_line(
        &self,
        id: RowId,
        pull: &PullRequest,
        background: ColorRole,
        cx: &Context<Self>,
    ) -> Div {
        let spot = Spot::Title(id);
        let labels = self.shows(spot).filter(|_| !pull.labels.is_empty());
        let labels = labels.map(|above| {
            // They start where the title ends, so the title under this one can still be read.
            // The space before them is as wide as the title, and gives way when they don't fit.
            let labels = div()
                .flex()
                .w_full()
                .child(
                    div()
                        .invisible()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .child(pull.title.clone()),
                )
                .child(div().flex_none().child(Tooltip::new(
                    div().flex().gap_1().py_0p5().children(pills(pull)),
                )));
            placed(labels, above, cx).left_0().w_full()
        });
        div()
            .relative()
            .flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .items_center()
            .pr_2()
            .typeset(cx.density().body)
            .text_color(cx.theme().colors.text)
            .child(
                self.watched(
                    div()
                        .id("title")
                        .debug_selector(|| format!("title:{}", pull.number))
                        .flex()
                        .min_w_0()
                        .h_full()
                        .items_center()
                        .child(self.shown_title(pull, background, cx)),
                    spot,
                    cx,
                ),
            )
            .children(self.stack_place(id, cx))
            .children(labels)
    }

    fn checks(&self, pull: &PullRequest, cx: &Context<Self>) -> Div {
        let colors = &cx.theme().colors;
        let checks = pull.checks;
        let mark = |icon, color| {
            Icon::new(icon)
                .size(IconSize::Medium)
                .color(color)
                .into_any_element()
        };
        let (icon, color) = if checks.failed > 0 {
            (
                mark(IconName::CircleX, colors.diff_removed),
                colors.diff_removed,
            )
        } else if checks.running > 0 {
            (
                Spinner::new("running")
                    .size(IconSize::Medium)
                    .color(colors.diff_modified)
                    .into_any_element(),
                colors.text_muted,
            )
        } else {
            (
                mark(IconName::CircleCheck, colors.diff_added),
                colors.text_muted,
            )
        };
        self.number_cell(Column::Checks, cx)
            .overflow_hidden()
            .when(checks.total() > 0, |cell| {
                cell.child(icon)
                    .child(div().text_color(color).child(format!(
                        "{}/{}",
                        checks.passed,
                        checks.total()
                    )))
            })
    }

    fn reviews(&self, id: RowId, pull: &PullRequest, cx: &Context<Self>) -> Stateful<Div> {
        let colors = &cx.theme().colors;
        let spot = Spot::Reviews(id);
        let cell = self
            .number_cell(Column::Review, cx)
            .id("reviews")
            .debug_selector(|| format!("reviews:{}", pull.number))
            .relative();
        let worded = self.columns.words_reviews();
        let words = |color| {
            div()
                .font_family(cx.theme().fonts.ui.clone())
                .typeset(cx.density().body)
                .text_color(color)
        };
        let Some(verdict) = pull.verdict() else {
            return match pull.draft {
                true => cell.child(draft_icon(colors)).when(worded, |cell| {
                    cell.child(words(colors.text_muted).child("Draft"))
                }),
                false => cell.when(worded, |cell| {
                    cell.child(words(colors.text_faint).child("Not reviewed"))
                }),
            };
        };
        let card = self.shows(spot).map(|above| {
            let now = self.now(cx);
            let reviewers = pull.reviews.iter().map(|review| Reviewer {
                name: review.by.clone(),
                mark: mark(review.verdict),
                age: age(now, review.at),
            });
            let pushed = pull.pushed_since_review().then(|| age(now, pull.pushed));
            let card = div()
                .id("reviews-card")
                .occlude()
                .on_hover(cx.listener(|page, on_card: &bool, _, cx| page.reach_card(*on_card, cx)))
                .child(ReviewsCard::new(reviewers.collect()).pushed(pushed));
            placed(card, above, cx).right_0()
        });
        let mark = mark(verdict);
        let cell = self
            .watched(cell, spot, cx)
            .child(mark.icon(colors))
            .children(card);
        cell.when(worded, |cell| {
            cell.child(words(colors.text).child(mark.name()))
        })
    }

    /// The lines added and removed, with a warning at the end when it conflicts.
    fn lines(&self, id: RowId, pull: &PullRequest, cx: &Context<Self>) -> Div {
        let colors = &cx.theme().colors;
        let files = match pull.files {
            1 => "1 file".to_string(),
            files => format!("{files} files"),
        };
        let count = |sign: char, count: usize, color| {
            (count > 0).then(|| {
                div()
                    .text_color(color)
                    .child(format!("{sign}{}", short(count)))
            })
        };
        let part = |name: &'static str| {
            div()
                .id(name)
                .relative()
                .flex()
                .items_center()
                .gap_1p5()
                .h_full()
        };
        let counts = part("lines")
            .flex_1()
            .children(count('+', pull.added, colors.diff_added))
            .children(count('−', pull.removed, colors.diff_removed));
        let conflict = pull.conflicts.then(|| {
            let mark = Icon::new(IconName::TriangleAlert)
                .size(IconSize::Medium)
                .color(colors.diff_modified);
            let tip = format!("Conflicts with {}", pull.base);
            self.tipped(part("conflict").child(mark), Spot::Conflict(id), tip, cx)
        });
        self.number_cell(Column::Lines, cx)
            .child(self.tipped(counts, Spot::Lines(id), files, cx))
            .children(conflict)
    }
}

/// Stands in the Review column of a draft nobody has reviewed.
pub(super) fn draft_icon(colors: &ThemeColors) -> Icon {
    Icon::new(IconName::GitPullRequestDraft)
        .size(IconSize::Medium)
        .color(colors.text_muted)
}

fn pills(pull: &PullRequest) -> impl Iterator<Item = LabelPill> {
    pull.labels.iter().map(|label| {
        let [red, green, blue] = label.color;
        LabelPill::new(label.name.clone(), program_color(red, green, blue))
    })
}

/// Text as digits that line up from row to row.
fn numbers(cell: Div, cx: &Context<Page>) -> Div {
    let density = cx.density();
    cell.font_family(cx.theme().fonts.code.clone())
        .typeset(match has_two_lines(density) {
            true => density.code,
            false => density.label,
        })
        .font_weight(FontWeight::NORMAL)
}

#[cfg(test)]
mod tests;

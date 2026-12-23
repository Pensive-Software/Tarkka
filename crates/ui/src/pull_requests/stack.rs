//! The icon a row starts with, which says whether its pull request is a draft, and where a stacked
//! one is in its stack.

use components::{FadeText, Icon, IconName};
use gpui::{Context, Div, FontWeight, Hsla, SharedString, Stateful, div, prelude::*};
use model::{PullRequest, PullRequests};
use theme::{ActiveTheme, ColorRole, Dp, IconSize, ThemeColors, Typeset, dp};

use super::{
    hover::Spot,
    page::Page,
    row::{RowId, has_two_lines},
};

/// The widest the titles of a stack get. A longer one fades out.
const TITLES: Dp = dp(360.);
/// The icon on a row of two lines, which stands beside both.
const TALL_ICON: Dp = dp(24.);
/// The ring of the row's fill that keeps the badge apart from the icon under it.
const BADGE_RING: Dp = dp(2.);

/// A stacked pull request, with the numbers of those in its stack, the one that merges first
/// first.
#[derive(Clone, Copy)]
struct Stacked<'a> {
    pulls: &'a PullRequests,
    stack: &'a [usize],
    number: usize,
}

impl Stacked<'_> {
    /// `2/3` for the second of three to merge.
    fn place(self) -> SharedString {
        let before = (self.stack.iter()).take_while(|&&number| number != self.number);
        format!("{}/{}", before.count() + 1, self.stack.len()).into()
    }

    /// Each one's title, with the one that merges first at the bottom.
    fn card(self, colors: &ThemeColors) -> Div {
        let pulls = (self.stack.iter().rev()).filter_map(|&number| self.pulls.get(number));
        let lines = pulls.map(|pull| {
            div()
                .debug_selector(|| format!("stacked:{}", pull.number))
                .flex()
                .items_center()
                .gap_2()
                .text_color(match pull.number == self.number {
                    true => colors.text_strong,
                    false => colors.text_muted,
                })
                .child(icon(pull, false, colors).size(IconSize::Medium))
                .child(FadeText::new(pull.title.clone(), |colors| {
                    colors.surface_raised
                }))
        });
        div()
            .flex()
            .flex_col()
            .gap_1p5()
            .max_w(TITLES)
            .py_1()
            .children(lines)
    }
}

fn icon(pull: &PullRequest, stacked: bool, colors: &ThemeColors) -> Icon {
    let name = match (stacked, pull.draft) {
        (true, _) => IconName::Layers,
        (false, true) => IconName::GitPullRequestDraft,
        (false, false) => IconName::GitPullRequest,
    };
    Icon::new(name).color(color(pull, colors))
}

fn color(pull: &PullRequest, colors: &ThemeColors) -> Hsla {
    match pull.draft {
        true => colors.text_muted,
        false => colors.diff_added,
    }
}

/// `place` on the bottom right corner of what it's in.
fn badge(place: SharedString, fill: Hsla, background: Hsla) -> Div {
    div()
        .absolute()
        .right(dp(-10.))
        .bottom(dp(-9.))
        .p(BADGE_RING)
        .rounded_full()
        .bg(background)
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .h(dp(14.))
                .min_w(dp(14.))
                .px(dp(4.))
                .rounded_full()
                .bg(fill)
                .text_size(dp(10.))
                .line_height(dp(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(background)
                .whitespace_nowrap()
                .child(place),
        )
}

impl Page {
    fn stacked<'a>(&self, number: usize, cx: &'a Context<Self>) -> Option<Stacked<'a>> {
        let pulls = self.finder.read(cx).pulls()?;
        let stack = pulls.stack(number)?;
        Some(Stacked {
            pulls,
            stack,
            number,
        })
    }

    /// The icon, which shows the stack under the pointer. On two lines it has its place in the
    /// stack on its corner.
    pub(super) fn state(
        &self,
        id: RowId,
        pull: &PullRequest,
        background: ColorRole,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let colors = &cx.theme().colors;
        let stacked = self.stacked(pull.number, cx);
        let icon = icon(pull, stacked.is_some(), colors);
        let state = div()
            .id("state")
            .debug_selector(|| format!("state:{}", pull.number))
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .h_full();
        let state = match has_two_lines(cx.density()) {
            true => {
                let badge = stacked
                    .map(|stacked| badge(stacked.place(), color(pull, colors), background(colors)));
                state.mr(dp(18.)).child(
                    div()
                        .relative()
                        .child(icon.exact_size(TALL_ICON))
                        .children(badge),
                )
            }
            false => state.pr_2().child(icon),
        };
        match stacked {
            Some(stacked) => self.tipped(state, Spot::Stack(id), stacked.card(colors), cx),
            None => state,
        }
    }

    /// Its place in the stack, for a row of one line.
    pub(super) fn stack_place(&self, id: RowId, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let stacked = self.stacked(id.number, cx)?;
        let colors = &cx.theme().colors;
        let label = div()
            .id("stack-place")
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .h_full()
            .pl_2()
            .typeset(cx.density().label)
            .font_weight(FontWeight::NORMAL)
            .text_color(colors.text_muted)
            .whitespace_nowrap()
            .child(stacked.place());
        let card = stacked.card(colors);
        Some(self.tipped(label, Spot::StackPlace(id), card, cx))
    }
}

#[cfg(test)]
mod tests;

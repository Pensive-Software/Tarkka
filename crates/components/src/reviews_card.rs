//! What each reviewer said about a pull request, a line for each, with whether commits came after.

use gpui::{AnyElement, App, Div, Hsla, SharedString, Window, div, prelude::*};
use theme::{ActiveTheme, Dp, IconSize, Shadow, ThemeColors, Typeset, dp};

use crate::{Avatar, Icon, IconName, StatusMark, menu::menu_divider};

const VERDICT: Dp = dp(150.);
const AGE: Dp = dp(28.);
const PICTURE: Dp = dp(16.);

/// How a review leaves a pull request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviewMark {
    Approved,
    ChangesRequested,
    Commented,
    /// It stopped counting.
    Dismissed,
}

impl ReviewMark {
    pub fn icon(self, colors: &ThemeColors) -> Icon {
        Icon::new(match self {
            Self::Approved => IconName::MessageSquareCheck,
            Self::ChangesRequested => IconName::MessageSquareWarning,
            Self::Commented | Self::Dismissed => IconName::MessageSquare,
        })
        .size(IconSize::Medium)
        .color(self.color(colors))
    }

    fn color(self, colors: &ThemeColors) -> Hsla {
        match self {
            Self::Approved => colors.diff_added,
            Self::ChangesRequested => colors.diff_modified,
            Self::Commented | Self::Dismissed => colors.text_muted,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Approved => "Approved",
            Self::ChangesRequested => "Changes requested",
            Self::Commented => "Commented",
            Self::Dismissed => "Dismissed",
        }
    }
}

pub struct Reviewer {
    pub name: SharedString,
    pub mark: ReviewMark,
    pub age: SharedString,
}

/// Whatever draws it over other things occludes them, so that it can tell when the pointer's on it.
#[derive(IntoElement)]
pub struct ReviewsCard {
    reviewers: Vec<Reviewer>,
    pushed: Option<SharedString>,
}

impl ReviewsCard {
    pub fn new(reviewers: Vec<Reviewer>) -> Self {
        Self {
            reviewers,
            pushed: None,
        }
    }

    /// How long ago commits were pushed that came after every review.
    pub fn pushed(mut self, age: Option<SharedString>) -> Self {
        self.pushed = age;
        self
    }
}

impl RenderOnce for ReviewsCard {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = &cx.theme().colors;
        let density = cx.density();
        let line =
            |picture: AnyElement, name: SharedString, verdict: Option<Div>, age: SharedString| {
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .h(density.row_height - dp(2.))
                    .px_1p5()
                    .child(picture)
                    .child(
                        div()
                            .flex_1()
                            .mr_2()
                            .text_color(colors.text_strong)
                            .child(name),
                    )
                    .children(verdict)
                    .child(
                        div()
                            .w(AGE)
                            .text_right()
                            .text_color(colors.text_muted)
                            .child(age),
                    )
            };
        let reviewers = self.reviewers.into_iter().map(|reviewer| {
            let name = reviewer.name.clone();
            let picture = Avatar::new(name.clone()).small().into_any_element();
            let verdict = div()
                .flex()
                .flex_none()
                .items_center()
                .gap_1p5()
                .w(VERDICT)
                .text_color(reviewer.mark.color(colors))
                .child(reviewer.mark.icon(colors))
                .child(reviewer.mark.name());
            line(picture, reviewer.name, Some(verdict), reviewer.age)
                .debug_selector(|| format!("reviewer:{name}"))
        });
        let pushed = self.pushed.map(|age| {
            let dot = div()
                .flex()
                .justify_center()
                .w(PICTURE)
                .child(StatusMark::Dot(|colors| colors.accent_fg));
            line(dot.into_any_element(), "New commits".into(), None, age)
        });
        let divider = pushed.is_some().then(|| menu_divider(cx));
        div()
            .min_w(dp(340.))
            .p_1()
            .rounded(density.radius_lg)
            .border_1()
            .border_color(colors.border)
            .bg(colors.surface_raised)
            .shadow(Shadow::Small.layers(cx))
            .typeset(density.small)
            .whitespace_nowrap()
            .children(reviewers)
            .children(divider)
            .children(pushed)
    }
}

#[cfg(feature = "mocks")]
pub(crate) fn mocks() -> Vec<mock::Mock> {
    fn reviewer(name: &'static str, mark: ReviewMark) -> Reviewer {
        Reviewer {
            name: name.into(),
            mark,
            age: "15w".into(),
        }
    }
    vec![
        mock::Mock::component("reviews_card", "gallery", || {
            let several = ReviewsCard::new(vec![
                reviewer("noor", ReviewMark::ChangesRequested),
                reviewer("leif", ReviewMark::Approved),
                reviewer("amal", ReviewMark::Commented),
                reviewer("emil", ReviewMark::Dismissed),
            ])
            .pushed(Some("4w".into()));
            let one = ReviewsCard::new(vec![reviewer("leif", ReviewMark::Approved)]);
            crate::Gallery::new("ReviewsCard")
                .section(
                    "Reviews",
                    [
                        ("Every kind, then commits", several.into_any_element()),
                        ("One", one.into_any_element()),
                    ],
                )
                .into_any_element()
        })
        .size(960., 320.),
    ]
}

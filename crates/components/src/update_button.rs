//! The title bar's Update button, there while a newer Tarkka is: a click asks for it, a fill shows
//! how much of it has downloaded, and a card under the button says what it changes.

use std::rc::Rc;

use gpui::{
    Anchor, AnyElement, App, ElementId, FontWeight, Pixels, ScrollHandle, SharedString, Window,
    anchored, deferred, div, point, prelude::*, relative,
};
use markdown::Document;
use theme::{ActiveTheme, Dp, HAIRLINE, IconSize, Shadow, Typeset, dp};

use crate::{
    Callback, Icon, IconName, MarkdownText, OnClick as _, Tone, callback, child_id,
    fade_text::scroll_fades,
    outcome,
    title_bar::{bar_height, nested},
};

const CARD_WIDTH: Dp = dp(380.);
const CARD_PADDING: Dp = dp(12.);
/// Longer notes scroll.
const TALLEST_NOTES: Dp = dp(320.);
/// Kept between the card and the window's edges.
const CARD_MARGIN: Dp = dp(8.);

/// How far along the update is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum UpdateState {
    Available,
    /// Tarkka can't install it, so the user downloads it from a web page.
    Elsewhere,
    /// How much of it there is, from 0 to 1.
    Downloading(f32),
    Downloaded,
}

#[derive(IntoElement)]
pub struct UpdateButton {
    state: UpdateState,
    changelog: Option<(SharedString, Rc<Document>)>,
    scrolled: Dp,
    outcome: Tone,
    notice: Option<AnyElement>,
    corner_radius: Option<Dp>,
    on_click: Option<Callback<()>>,
    on_hover: Option<Callback<bool>>,
    on_hover_card: Option<Callback<bool>>,
}

impl UpdateButton {
    pub fn new(state: UpdateState) -> Self {
        Self {
            state,
            changelog: None,
            scrolled: dp(0.),
            outcome: Tone::Neutral,
            notice: None,
            corner_radius: None,
            on_click: None,
            on_hover: None,
            on_hover_card: None,
        }
    }

    /// Shows the card under it, with what `version` changes. Its owner keeps whether it's open.
    pub fn changelog(mut self, version: impl Into<SharedString>, notes: Rc<Document>) -> Self {
        self.changelog = Some((version.into(), notes));
        self
    }

    /// How its last use went, shown on it for a moment as an outline in the tone's hue.
    pub fn outcome(mut self, outcome: Tone) -> Self {
        self.outcome = outcome;
        self
    }

    /// Shown under the button in place of the card, such as why the download failed.
    pub fn notice(mut self, notice: Option<AnyElement>) -> Self {
        self.notice = notice;
        self
    }

    /// Rounds its top right corner by `radius` where that's rounder than its own, for in the
    /// window's corner.
    pub fn corner_radius(mut self, radius: Option<Dp>) -> Self {
        self.corner_radius = radius;
        self
    }

    /// Called on a click, unless it's downloading.
    pub fn on_click(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(callback(handler));
        self
    }

    /// Called as the pointer reaches the button, with true, and as it leaves.
    pub fn on_hover(mut self, handler: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_hover = Some(Rc::new(handler));
        self
    }

    /// The same for the card.
    pub fn on_hover_card(
        mut self,
        handler: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_hover_card = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for UpdateButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = ElementId::Name("update".into());
        let below = match (self.notice, self.changelog) {
            (Some(notice), _) => Some(notice),
            (None, Some((version, notes))) => {
                let card = card(&id, version, notes, self.scrolled, self.state, window, cx);
                let card = div()
                    .id(child_id(&id, "card"))
                    .debug_selector(|| "update-card".into())
                    .occlude()
                    .when_some(self.on_hover_card, |card, handler| {
                        card.on_hover(move |&on, window, cx| handler(on, window, cx))
                    })
                    .child(card);
                Some(card.into_any_element())
            }
            (None, None) => None,
        };
        let margin = CARD_MARGIN.to_pixels(window.rem_size());
        let below = below.map(|below| {
            let below = anchored()
                .anchor(Anchor::TopRight)
                .snap_to_window_with_margin(margin)
                .child(below);
            div()
                .absolute()
                .top_full()
                .right_0()
                .mt_1p5()
                .child(deferred(below).priority(1))
        });
        let colors = &cx.theme().colors;
        let density = cx.density();
        let corner_radius = nested(density.radius_md, self.corner_radius);
        let edge = colors.border;
        let (label, downloaded) = match self.state {
            UpdateState::Available | UpdateState::Elsewhere => ("Update", None),
            UpdateState::Downloading(share) => ("Updating", Some(share.clamp(0., 1.))),
            UpdateState::Downloaded => ("Restart to update", None),
        };
        let fill = downloaded.map(|share| {
            div()
                .absolute()
                .inset_0()
                .overflow_hidden()
                .rounded(density.radius_md)
                .rounded_tr(corner_radius)
                .child(div().h_full().w(relative(share)).bg(colors.border))
        });
        let button = div()
            .id(id.clone())
            .debug_selector(move || format!("update:{label}"))
            .occlude()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap_1p5()
            .h(density.title_button_height)
            .pl_2()
            .pr_2p5()
            .rounded(density.radius_md)
            .rounded_tr(corner_radius)
            .border_1()
            .bg(colors.surface_raised)
            .typeset(density.small)
            .text_color(colors.text)
            .whitespace_nowrap()
            .children(fill)
            .child(
                Icon::new(match self.state {
                    UpdateState::Downloaded => IconName::RotateCcw,
                    _ => IconName::ArrowDownToLine,
                })
                .size(IconSize::Medium)
                .color(colors.text),
            )
            .child(div().relative().child(label))
            .when(downloaded.is_none(), |button| {
                button
                    .hover(|button| button.bg(colors.surface_selected))
                    .on_click_callback(self.on_click)
            })
            .when_some(self.on_hover, |button, handler| {
                button.on_hover(move |&on, window, cx| handler(on, window, cx))
            });
        let button = outcome::outline(button, &id, Some(edge), self.outcome, window, cx);
        div().relative().flex_none().child(button).children(below)
    }
}

/// What `version` changes, and what a click on the button does. It's no larger than the window has
/// room for under the title bar, so it never covers the button.
fn card(
    id: &ElementId,
    version: SharedString,
    notes: Rc<Document>,
    scrolled: Dp,
    state: UpdateState,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let start = scrolled.to_pixels(window.rem_size());
    let scroll = window.use_keyed_state(child_id(id, "scroll"), cx, |_, _| {
        let scroll = ScrollHandle::new();
        scroll.set_offset(point(Pixels::ZERO, -start));
        scroll
    });
    let scroll = scroll.read(cx);
    let theme = cx.theme();
    let colors = &theme.colors;
    let density = cx.density();
    let (rem, room) = (window.rem_size(), window.viewport_size());
    let margin = CARD_MARGIN.to_pixels(rem);
    let width = (CARD_WIDTH.to_pixels(rem)).min(room.width - margin * 2.);
    let tallest = room.height - bar_height(density).to_pixels(rem) - margin;
    let inside = width - (CARD_PADDING * 2.).to_pixels(rem) - HAIRLINE * 2.;
    let notes = (!notes.blocks.is_empty()).then(|| {
        let notes = MarkdownText::new(child_id(id, "changelog"), notes, inside).small();
        let notes = div()
            .id(child_id(id, "notes"))
            .min_h_0()
            .max_h(TALLEST_NOTES)
            .overflow_y_scroll()
            .track_scroll(scroll)
            .px(CARD_PADDING)
            .pb_2()
            .child(notes);
        div()
            .relative()
            .flex()
            .flex_col()
            .min_h_0()
            .child(notes)
            .child(scroll_fades(scroll, colors.surface_raised, dp(0.)))
    });
    let next: SharedString = match state {
        UpdateState::Available => "Click Update to download it and restart Tarkka".into(),
        UpdateState::Elsewhere => "Click Update to open the download page".into(),
        UpdateState::Downloading(share) => {
            let percent = (share.clamp(0., 1.) * 100.).round();
            format!("{percent}% downloaded. Tarkka restarts once it has the rest").into()
        }
        UpdateState::Downloaded => "Downloaded. Tarkka restarts to install it".into(),
    };
    div()
        .flex()
        .flex_col()
        .w(width)
        .max_h(tallest)
        .rounded(density.radius_md)
        .border_1()
        .border_color(colors.border)
        .bg(colors.surface_raised)
        .shadow(Shadow::Small.layers(cx))
        .font_family(theme.fonts.ui.clone())
        .typeset(density.small)
        .text_color(colors.text)
        .whitespace_normal()
        .child(
            div()
                .flex_none()
                .px(CARD_PADDING)
                .pt_2()
                .pb_1p5()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(colors.text_strong)
                .child(format!("New in Tarkka {version}")),
        )
        .children(notes)
        .child(
            div()
                .flex_none()
                .px(CARD_PADDING)
                .py_1p5()
                .border_t_1()
                .border_color(colors.border_subtle)
                .text_color(colors.text_muted)
                .child(next),
        )
}

#[cfg(feature = "mocks")]
mod mocks;
#[cfg(feature = "mocks")]
pub(crate) use mocks::mocks;

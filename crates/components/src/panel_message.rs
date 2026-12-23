//! What a panel shows in place of its content until it's read: a spinner, or why the read failed
//! with a button to try again.

use gpui::{App, ElementId, SharedString, Window, div, prelude::*};
use theme::{ActiveTheme, Dp, IconSize, Typeset, dp};

use crate::{Button, ButtonStyle, Callback, IconName, Spinner, Tone, callback, child_id};

/// The widest a failure's text runs, so it stays readable in a wide panel.
const MAX_WIDTH: Dp = dp(480.);

#[derive(IntoElement)]
pub struct PanelMessage {
    id: ElementId,
    state: State,
}

enum State {
    Loading(SharedString),
    Failed {
        title: SharedString,
        detail: SharedString,
        on_retry: Option<Callback<()>>,
    },
}

impl PanelMessage {
    /// A spinner over `label`, such as "Reading changes".
    pub fn loading(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            state: State::Loading(label.into()),
        }
    }

    /// `title`, such as "Couldn't read changes", over `detail`, the error that says why.
    pub fn failed(
        id: impl Into<ElementId>,
        title: impl Into<SharedString>,
        detail: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            state: State::Failed {
                title: title.into(),
                detail: detail.into(),
                on_retry: None,
            },
        }
    }

    /// Shows Try again under a failure, which calls `handler`.
    pub fn on_retry(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        if let State::Failed { on_retry, .. } = &mut self.state {
            *on_retry = Some(callback(handler));
        }
        self
    }
}

impl RenderOnce for PanelMessage {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = &cx.theme().colors;
        let density = cx.density();
        let message = div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_2()
            .px_6()
            .text_center();
        match self.state {
            State::Loading(label) => message
                .child(Spinner::new(child_id(&self.id, "spinner")).size(IconSize::Large))
                .child(
                    div()
                        .typeset(density.small)
                        .text_color(colors.text_faint)
                        .child(label),
                ),
            State::Failed {
                title,
                detail,
                on_retry,
            } => message
                .children(Tone::Error.icon(IconSize::Large, colors))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .max_w(MAX_WIDTH)
                        .gap(dp(6.))
                        .child(
                            div()
                                .typeset(density.body)
                                .text_color(colors.text_strong)
                                .child(title),
                        )
                        .child(
                            div()
                                .typeset(density.small)
                                .text_color(colors.text_muted)
                                .child(detail),
                        )
                        .children(on_retry.map(|retry| {
                            div().mt_1().child(
                                Button::new(child_id(&self.id, "retry"), "Try again")
                                    .icon(IconName::RefreshCw)
                                    .style(ButtonStyle::Outline)
                                    .small()
                                    .on_click(move |window, cx| retry((), window, cx)),
                            )
                        })),
                ),
        }
    }
}

#[cfg(feature = "mocks")]
mod mocks;
#[cfg(feature = "mocks")]
pub(crate) use mocks::mocks;

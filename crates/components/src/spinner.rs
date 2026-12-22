//! A loader icon that turns while work runs, in place of the icon of the control that started it.

mod arc;

use std::time::Duration;

use gpui::{Animation, App, ElementId, Hsla, Transformation, Window, percentage, prelude::*, svg};
use theme::{ActiveTheme, Dp, IconSize};

use self::arc::{Arc, ease_out};
use crate::{Animate, IconName, icon::Size};

/// How long one turn takes.
const TURN: Duration = Duration::from_millis(900);
/// How long one that grows in takes to.
const GROW: Duration = Duration::from_millis(450);

#[derive(IntoElement)]
pub struct Spinner {
    id: ElementId,
    size: Size,
    color: Option<Hsla>,
    grows_in: bool,
}

impl Spinner {
    /// A small spinner in `text_muted`.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            size: Size::Density(IconSize::Small),
            color: None,
            grows_in: false,
        }
    }

    /// A size that follows the density.
    pub fn size(mut self, size: IconSize) -> Self {
        self.size = Size::Density(size);
        self
    }

    /// An exact size, for a spinner larger than any icon, such as one that fills a screen.
    pub fn exact_size(mut self, size: Dp) -> Self {
        self.size = Size::Exact(size);
        self
    }

    pub fn color(mut self, color: Hsla) -> Self {
        self.color = Some(color);
        self
    }

    /// Starts as a dot that sweeps out into the arc, for one that shows up in empty space.
    pub fn grows_in(mut self) -> Self {
        self.grows_in = true;
        self
    }
}

impl RenderOnce for Spinner {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let size = self.size.resolve(cx);
        let color = self.color.unwrap_or(cx.theme().colors.text_muted);
        if self.grows_in {
            let whole = Arc {
                grown: 1.,
                color,
                size,
            };
            let grow = Animation::new(GROW).with_easing(ease_out);
            return whole
                .animate(self.id, grow, |arc, grown| Arc { grown, ..arc })
                .into_any_element();
        }
        svg()
            .path(IconName::LoaderCircle.path())
            .size(size)
            .flex_none()
            .text_color(color)
            .animate(self.id, Animation::new(TURN).repeat(), |icon, delta| {
                icon.with_transformation(Transformation::rotate(percentage(delta)))
            })
            .into_any_element()
    }
}

#[cfg(feature = "mocks")]
pub(crate) fn mocks() -> Vec<mock::Mock> {
    use gpui::div;

    /// One that grows in, this many milliseconds after it showed up.
    #[derive(IntoElement)]
    struct Moment(f32);

    impl RenderOnce for Moment {
        fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
            let share = |of: Duration| self.0 / of.as_millis() as f32;
            let grown = ease_out(share(GROW));
            let color = cx.theme().colors.text_muted;
            div()
                .size(theme::dp(32.))
                .child(arc::still(share(TURN), grown, color))
        }
    }

    vec![
        mock::Mock::component("spinner", "gallery", || {
            crate::Gallery::new("Spinner")
                .section(
                    "Sizes",
                    [
                        ("Small", Spinner::new("Small").size(IconSize::Small)),
                        ("Medium", Spinner::new("Medium").size(IconSize::Medium)),
                        ("Large", Spinner::new("Large").size(IconSize::Large)),
                        ("Exact 32", Spinner::new("Exact").exact_size(theme::dp(32.))),
                    ]
                    .map(|(label, spinner)| (label, spinner.into_any_element())),
                )
                .section(
                    "Growing in",
                    [0, 45, 90, 160, 270, 450]
                        .map(|ms| (format!("{ms} ms"), Moment(ms as f32).into_any_element())),
                )
                .into_any_element()
        })
        .size(600., 320.),
    ]
}

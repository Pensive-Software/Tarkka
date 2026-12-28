//! A comment's row in the list of them, which opens to all that was said.

use gpui::{AnyElement, App, ElementId, Pixels, SharedString, Window, div, prelude::*};
use theme::{ActiveTheme, ColorRole, Dp, Typeset, dp};

use crate::{
    Callback, Checkbox, OnClick as _, Part, Said, Thread, callback, child_id,
    comment_text::resolved,
    hover::{TracksHover as _, hover_state},
    thread::{Spacing, edge},
};

/// Between the tick, what was said and what's after it.
const GAP: Dp = dp(10.);
const PADDING: Dp = dp(18.);
const SPACING: Spacing = Spacing {
    left: dp(PADDING.0 + Checkbox::SIZE.0 + GAP.0),
    right: PADDING,
    line: dp(8.),
    after_text: GAP,
};

#[derive(IntoElement)]
pub struct CommentRow {
    id: ElementId,
    thread: Thread,
    place: SharedString,
    included: bool,
    stripe: bool,
    resolved: bool,
    detail: Option<AnyElement>,
    on_click: Option<Callback<()>>,
    on_include: Option<Callback<()>>,
}

impl CommentRow {
    /// A comment and the replies to it, with the lines it's on, such as "53-55", in a list `width`
    /// wide.
    pub fn new(
        id: impl Into<ElementId>,
        said: impl IntoIterator<Item = Said>,
        place: impl Into<SharedString>,
        width: Pixels,
    ) -> Self {
        let id = id.into();
        Self {
            thread: Thread::new(id.clone(), said, width).spacing(SPACING),
            id,
            place: place.into(),
            included: true,
            stripe: false,
            resolved: false,
            detail: None,
            on_click: None,
            on_include: None,
        }
    }

    /// How wide what's under an open one is, in a list `width` wide.
    pub fn detail_width(width: Pixels, window: &Window) -> Pixels {
        width - (SPACING.left + SPACING.right).to_pixels(window.rem_size())
    }

    /// Whether its one line shows who said it, which a list of your own comments leaves out.
    pub fn named(mut self, named: bool) -> Self {
        self.thread = self.thread.named(named);
        self
    }

    /// Whether it goes in what's sent or copied. One that doesn't is grayed.
    pub fn included(mut self, included: bool) -> Self {
        self.included = included;
        self
    }

    /// Why it isn't saved, which shows once it's open.
    pub fn problem(mut self, problem: impl Into<SharedString>) -> Self {
        self.thread = self.thread.problem(problem);
        self
    }

    /// Says that it's resolved, for one that isn't under a title that does.
    pub fn resolved(mut self, resolved: bool) -> Self {
        self.resolved = resolved;
        self
    }

    /// Fills it faintly, for every other row.
    pub fn stripe(mut self, stripe: bool) -> Self {
        self.stripe = stripe;
        self
    }

    /// Opens it to everything that was said, with `detail` under it.
    pub fn open(mut self, detail: impl IntoElement) -> Self {
        self.detail = Some(detail.into_any_element());
        self
    }

    pub fn on_click(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(callback(handler));
        self
    }

    pub fn on_include(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_include = Some(callback(handler));
        self
    }

    /// Called with a part of one of the comments that was clicked, and which comment it's in.
    pub fn on_turn(
        mut self,
        handler: impl Fn((usize, Part), &mut Window, &mut App) + 'static,
    ) -> Self {
        self.thread = self.thread.on_turn(handler);
        self
    }
}

impl RenderOnce for CommentRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let hovered = hover_state(&self.id, window, cx);
        let colors = &cx.theme().colors;
        let open = self.detail.is_some();
        // Known here, and not only to the row's style, since the text fades into it.
        let background: ColorRole = match (open, *hovered.read(cx), self.stripe) {
            (true, ..) => |colors| colors.surface_app,
            (_, true, _) => |colors| colors.surface_hover,
            (.., true) => |colors| colors.surface_panel,
            _ => |colors| colors.surface_app,
        };
        let tick = Checkbox::new(child_id(&self.id, "include"), self.included)
            .when_some(self.on_include, |tick, handler| {
                tick.on_click(move |window, cx| handler((), window, cx))
            });
        let place = div()
            .flex()
            .flex_none()
            .gap_3()
            .text_color(colors.text_muted)
            .children(self.resolved.then(|| resolved(cx)).flatten())
            .child(self.place);
        let thread = self
            .thread
            .open(open)
            .behind(background)
            .before(
                div()
                    .pl(PADDING)
                    // Centered on the line with the name.
                    .when(open, |tick| tick.pt(dp(2.)))
                    .child(tick),
            )
            .end(place);
        div()
            .id(self.id)
            .debug_selector(move || match open {
                true => "comment-open".into(),
                false => "comment-row".into(),
            })
            .relative()
            .w_full()
            .typeset(cx.density().body)
            .text_color(match open || self.included {
                true => colors.text,
                false => colors.text_faint,
            })
            .whitespace_nowrap()
            .bg(background(colors))
            .track_hover(hovered)
            .when(open, |row| {
                row.border_y_1().border_color(colors.border).pb_3()
            })
            .on_click_callback(self.on_click)
            .child(thread)
            .children(
                self.detail
                    .map(|detail| div().pl(SPACING.left).pr(SPACING.right).child(detail)),
            )
            .when(open, |row| row.child(edge(cx)))
    }
}

#[cfg(feature = "mocks")]
mod mocks;
#[cfg(feature = "mocks")]
pub(crate) use mocks::mocks;

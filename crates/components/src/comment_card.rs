//! The comments on some lines of code, drawn under the last of them: one line until it's open,
//! then everything that was said.

use std::rc::Rc;

use gpui::{
    AnyElement, App, AvailableSpace, Div, ElementId, Pixels, Window, div, prelude::*, size,
};
use theme::{ActiveTheme, ColorRole, Density, Dp, Typeset, dp};

use crate::{
    Callback, DiffRow, OnClick as _, Part, Said, callback, child_id, comment_text::SaidInFull,
};

/// The space around the card.
const ABOVE: Dp = dp(4.);
const BELOW: Dp = dp(8.);
pub(crate) const RIGHT: Dp = dp(14.);
pub(crate) const WIDEST: Dp = dp(760.);
const PADDING_X: Dp = dp(12.);
const PADDING_Y: Dp = dp(5.);
const BORDER: Dp = dp(1.);

#[derive(IntoElement)]
pub struct CommentCard {
    id: ElementId,
    said: Vec<Said>,
    width: Pixels,
    open: bool,
    current: bool,
    on_click: Option<Callback<()>>,
    on_edit: Option<Callback<()>>,
    on_delete: Option<Callback<()>>,
    on_turn: Option<Callback<(usize, Part)>>,
}

impl CommentCard {
    /// A comment and the replies to it, on a page `width` wide.
    pub fn new(
        id: impl Into<ElementId>,
        said: impl IntoIterator<Item = Said>,
        width: Pixels,
    ) -> Self {
        Self {
            id: id.into(),
            said: said.into_iter().collect(),
            width,
            open: false,
            current: false,
            on_click: None,
            on_edit: None,
            on_delete: None,
            on_turn: None,
        }
    }

    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    /// Whether it's the one being read in the list of comments.
    pub fn current(mut self, current: bool) -> Self {
        self.current = current;
        self
    }

    pub fn on_click(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(callback(handler));
        self
    }

    /// Makes it one that isn't sent yet, which is always open and can change.
    pub fn unsent(
        mut self,
        on_edit: impl Fn(&mut Window, &mut App) + 'static,
        on_delete: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        self.open = true;
        self.on_edit = Some(callback(on_edit));
        self.on_delete = Some(callback(on_delete));
        self
    }

    /// Called with a part of one of the comments that was clicked, and which comment it's in.
    pub fn on_turn(
        mut self,
        handler: impl Fn((usize, Part), &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_turn = Some(Rc::new(handler));
        self
    }

    /// How tall one that's closed is with the space around it.
    pub fn closed_height(density: &Density) -> Dp {
        ABOVE + (BORDER + PADDING_Y) * 2. + density.body.line_height + BELOW
    }

    /// How tall it is with the space around it, so a page can place what's under it without
    /// drawing it. Only for while a view draws.
    pub fn height(self, window: &mut Window, cx: &mut App) -> Pixels {
        let space = size(
            AvailableSpace::Definite(self.width),
            AvailableSpace::MinContent,
        );
        let mut card = self.into_any_element();
        card.layout_as_root(space, window, cx).height
    }

    /// How wide the card is inside its border.
    fn inside(&self, window: &Window) -> Pixels {
        let rem = window.rem_size();
        let room = self.width - (DiffRow::CONTENT_START + RIGHT).to_pixels(rem);
        room.min(WIDEST.to_pixels(rem)) - (BORDER * 2.).to_pixels(rem)
    }
}

/// "2 replies", or nothing when there are none.
pub(crate) fn replies(said: &[Said]) -> Option<String> {
    match said.len() {
        0 | 1 => None,
        2 => Some("1 reply".into()),
        count => Some(format!("{} replies", count - 1)),
    }
}

/// The handler for the comment at `index` of a thread's.
pub(crate) fn turns(
    handler: &Option<Callback<(usize, Part)>>,
    index: usize,
) -> Option<Callback<Part>> {
    let handler = handler.clone()?;
    Some(Rc::new(move |part, window, cx| {
        handler((index, part), window, cx)
    }))
}

impl RenderOnce for CommentCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let inside = self.inside(window);
        let theme = cx.theme();
        let colors = &theme.colors;
        let density = cx.density();
        let id = self.id.clone();
        let action = |label: &'static str, handler: Option<Callback<()>>| {
            div()
                .id(child_id(&id, label))
                .debug_selector(move || format!("comment-action:{label}"))
                .flex_none()
                .hover(|action| action.text_color(colors.text_strong))
                .on_click_callback(handler)
                .child(label)
        };
        let mut changes = self.on_edit.is_some().then(|| {
            div()
                .flex()
                .flex_none()
                .gap_3()
                .text_color(colors.text_muted)
                .child("Not sent")
                .child(action("Edit", self.on_edit.clone()))
                .child(action("Delete", self.on_delete.clone()))
                .into_any_element()
        });
        let rows: Vec<AnyElement> = match self.open {
            true => {
                let said = self.said.into_iter().enumerate();
                said.map(|(index, said)| {
                    let id = child_id(&id, index.to_string());
                    SaidInFull::new(id, said, inside, (PADDING_X, PADDING_X))
                        .when(index % 2 == 1, SaidInFull::stripe)
                        .after(changes.take())
                        .on_turn(turns(&self.on_turn, index))
                        .into_any_element()
                })
                .collect()
            }
            false => {
                let replies = replies(&self.said).map(|replies| {
                    div()
                        .flex_none()
                        .text_color(colors.text_muted)
                        .child(replies)
                });
                let line = self.said.first().map(|said| {
                    let background: ColorRole = |colors| colors.surface_app;
                    div()
                        .flex()
                        .gap_3()
                        .px(PADDING_X)
                        .py(PADDING_Y)
                        .child(said.brief(child_id(&id, "brief"), true, background, cx))
                        .children(replies)
                        .into_any_element()
                });
                line.into_iter().collect()
            }
        };
        div()
            .pt(ABOVE)
            .pb(BELOW)
            .pl(DiffRow::CONTENT_START)
            .pr(RIGHT)
            .font_family(theme.fonts.ui.clone())
            .typeset(density.body)
            .text_color(colors.text)
            .child(
                div()
                    .id(self.id)
                    .debug_selector(|| "comment-card".into())
                    .relative()
                    .w_full()
                    .max_w(WIDEST)
                    .overflow_hidden()
                    .rounded(density.radius_md)
                    .border_1()
                    .border_color(colors.control_outline)
                    .bg(colors.surface_app)
                    .when(self.on_click.is_some(), |card| {
                        card.hover(|card| card.border_color(colors.text_faint))
                    })
                    .on_click_callback(self.on_click)
                    .children(rows)
                    .when(self.current, |card| {
                        card.child(
                            edge(|colors| colors.accent_solid, cx).rounded_l(density.radius_md),
                        )
                    }),
            )
    }
}

/// The bar down the left of the comment being read.
pub(crate) fn edge(color: ColorRole, cx: &App) -> Div {
    div()
        .absolute()
        .left_0()
        .top_0()
        .bottom_0()
        .w(dp(4.))
        .bg(color(&cx.theme().colors))
}

#[cfg(feature = "mocks")]
mod mocks;
#[cfg(feature = "mocks")]
pub(crate) use mocks::{mocks, said};

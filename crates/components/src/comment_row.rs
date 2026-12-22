//! A comment's row in the list of them, which opens to all that was said.

use std::rc::Rc;

use gpui::{AnyElement, App, ElementId, Pixels, SharedString, Window, div, prelude::*};
use theme::{ActiveTheme, ColorRole, Dp, Typeset, dp};

use crate::{
    Callback, Checkbox, OnClick as _, Part, Said, callback, child_id,
    comment_card::{edge, replies, turns},
    comment_text::SaidInFull,
};

/// Between the tick and what was said.
const GAP: Dp = dp(10.);
const PADDING: Dp = dp(18.);

#[derive(IntoElement)]
pub struct CommentRow {
    id: ElementId,
    said: Vec<Said>,
    width: Pixels,
    place: SharedString,
    named: bool,
    included: bool,
    stripe: bool,
    detail: Option<AnyElement>,
    on_click: Option<Callback<()>>,
    on_include: Option<Callback<()>>,
    on_turn: Option<Callback<(usize, Part)>>,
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
        Self {
            id: id.into(),
            said: said.into_iter().collect(),
            width,
            place: place.into(),
            named: true,
            included: true,
            stripe: false,
            detail: None,
            on_click: None,
            on_include: None,
            on_turn: None,
        }
    }

    /// Whether its one line says who said it, which a list of your own comments leaves out.
    pub fn named(mut self, named: bool) -> Self {
        self.named = named;
        self
    }

    /// Whether it goes in what's sent or copied. One that doesn't is grayed.
    pub fn included(mut self, included: bool) -> Self {
        self.included = included;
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
        self.on_turn = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for CommentRow {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = &cx.theme().colors;
        let density = cx.density();
        let open = self.detail.is_some();
        let stripe = self.stripe && !open;
        let mut tick = Some(
            Checkbox::new(child_id(&self.id, "include"), self.included)
                .when_some(self.on_include, |tick, handler| {
                    tick.on_click(move |window, cx| handler((), window, cx))
                }),
        );
        let place = div()
            .flex_none()
            .text_color(colors.text_muted)
            .child(self.place);
        let rows: Vec<AnyElement> = match open {
            true => {
                let mut place = Some(place.into_any_element());
                let said = self.said.into_iter().enumerate();
                said.map(|(index, said)| {
                    let id = child_id(&self.id, index.to_string());
                    let left = PADDING + Checkbox::SIZE + GAP;
                    let tick = tick.take().map(|tick| {
                        // Centered on the line with the name.
                        div().pl(PADDING).pt(dp(2.)).child(tick).into_any_element()
                    });
                    SaidInFull::new(id, said, self.width, (left, PADDING))
                        .when(index % 2 == 1, SaidInFull::stripe)
                        .before(tick)
                        .after(place.take())
                        .on_turn(turns(&self.on_turn, index))
                        .into_any_element()
                })
                .collect()
            }
            false => {
                let background: ColorRole = match stripe {
                    true => |colors| colors.surface_raised,
                    false => |colors| colors.surface_app,
                };
                let replies = replies(&self.said);
                let id = child_id(&self.id, "brief");
                let brief = self
                    .said
                    .first()
                    .map(|said| said.brief(id, self.named, background, cx));
                let line = div()
                    .flex()
                    .gap(GAP)
                    .px(PADDING)
                    .py_2()
                    .text_color(match self.included {
                        true => colors.text,
                        false => colors.text_faint,
                    })
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .w(Checkbox::SIZE)
                            .h(density.body.line_height)
                            .children(tick),
                    )
                    .children(brief)
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .gap_3()
                            .text_color(colors.text_muted)
                            .children(replies)
                            .child(place),
                    );
                vec![line.into_any_element()]
            }
        };
        div()
            .id(self.id)
            .debug_selector(move || match open {
                true => "comment-open".into(),
                false => "comment-row".into(),
            })
            .group("comment")
            .relative()
            .w_full()
            .typeset(density.body)
            .whitespace_nowrap()
            .bg(match stripe {
                true => colors.surface_raised,
                false => colors.surface_app,
            })
            .when(open, |row| {
                row.border_y_1().border_color(colors.border).pb_3()
            })
            .on_click_callback(self.on_click)
            .children(rows)
            .children(self.detail.map(|detail| {
                div()
                    .pl(PADDING + Checkbox::SIZE + GAP)
                    .pr(PADDING)
                    .child(detail)
            }))
            .map(|row| match open {
                true => row.child(edge(|colors| colors.accent_solid, cx)),
                false => row.child(
                    div()
                        .absolute()
                        .inset_0()
                        .invisible()
                        .group_hover("comment", |edge| edge.visible())
                        .child(edge(|colors| colors.accent_border, cx)),
                ),
            })
    }
}

#[cfg(feature = "mocks")]
pub(crate) fn mocks() -> Vec<mock::Mock> {
    use crate::{CommentTitle, comment_card::said};

    #[derive(IntoElement)]
    struct List;

    impl RenderOnce for List {
        fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
            const WIDTH: Dp = dp(560.);
            let width = WIDTH.to_pixels(window.rem_size());
            let long = || {
                said(&[
                    (
                        "mira",
                        "Does a hold *ever* get cleared on its own? It looks like `holds` only grows, which the office would notice by noon.",
                    ),
                    ("jonas", "The keeper drops it when the boat leaves."),
                ])
            };
            let row = |id: &'static str, said, place: &'static str| {
                CommentRow::new(id, said, place, width)
            };
            div()
                .w(WIDTH)
                .child(CommentTitle::file("hold.rs", "crates/ferry/src/holds", 5))
                .child(row("closed", long(), "53-55"))
                .child(
                    row(
                        "striped",
                        said(&[("jonas", "Nothing reads this yet.")]),
                        "60",
                    )
                    .stripe(true)
                    .included(false),
                )
                .child(row("open", long(), "78").open("The code and its buttons go here"))
                .child(row(
                    "suggestion",
                    said(&[("mira", "```suggestion\nlet pier = hold.pier;\n```")]),
                    "81",
                ))
                .child(
                    row("yours", said(&[("You", "Say **which** pier.")]), "90")
                        .named(false)
                        .stripe(true),
                )
                .child(CommentTitle::resolved(2, false, |_, _| {}))
        }
    }

    vec![
        mock::Mock::component("comment_row", "gallery", || {
            crate::Gallery::new("CommentRow")
                .section(
                    "A list",
                    [(
                        "A file's title, a row, one left out, an open one, a suggestion, your own and the resolved ones",
                        List.into_any_element(),
                    )],
                )
                .into_any_element()
        })
        .size(700., 560.),
    ]
}

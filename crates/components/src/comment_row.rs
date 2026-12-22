//! A comment's row in the list of them, which opens to all that was said.

use gpui::{AnyElement, App, ElementId, SharedString, Window, div, prelude::*};
use theme::{ActiveTheme, ColorRole, Dp, Typeset, dp};

use crate::{
    Callback, Checkbox, FadeText, OnClick as _, Said, callback, child_id,
    comment_card::{GAP, author, edge, replies},
};

const PADDING: Dp = dp(18.);

#[derive(IntoElement)]
pub struct CommentRow {
    id: ElementId,
    said: Vec<Said>,
    place: SharedString,
    named: bool,
    included: bool,
    stripe: bool,
    detail: Option<AnyElement>,
    on_click: Option<Callback<()>>,
    on_include: Option<Callback<()>>,
}

impl CommentRow {
    /// A comment and the replies to it, with the lines it's on, such as "53-55".
    pub fn new(
        id: impl Into<ElementId>,
        said: impl IntoIterator<Item = Said>,
        place: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            said: said.into_iter().collect(),
            place: place.into(),
            named: true,
            included: true,
            stripe: false,
            detail: None,
            on_click: None,
            on_include: None,
        }
    }

    /// Whether to say who said it, which a list of your own comments leaves out.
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
}

impl RenderOnce for CommentRow {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = &cx.theme().colors;
        let density = cx.density();
        let open = self.detail.is_some();
        let stripe = self.stripe && !open;
        let count = if open { self.said.len() } else { 1 };
        let mut replies = replies(&self.said).filter(|_| !open);
        let mut place = Some(self.place);
        let mut tick = Some(
            Checkbox::new(child_id(&self.id, "include"), self.included)
                .when_some(self.on_include, |tick, handler| {
                    tick.on_click(move |window, cx| handler((), window, cx))
                }),
        );
        let named = self.named;
        let included = self.included;
        let rows = self.said.into_iter().take(count).map(|said| {
            let background: ColorRole = match stripe {
                true => |colors| colors.comment_stripe,
                false => |colors| colors.surface_app,
            };
            let text = match open {
                true => div()
                    .whitespace_normal()
                    .text_color(colors.text_strong)
                    .child(said.text.clone())
                    .into_any_element(),
                false => div()
                    .text_color(if included {
                        colors.text
                    } else {
                        colors.text_faint
                    })
                    .child(FadeText::new(said.in_brief()).background(background))
                    .into_any_element(),
            };
            div()
                .flex()
                .gap(GAP)
                .px(PADDING)
                .py_2()
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .w(Checkbox::SIZE)
                        .h(density.body.line_height)
                        .children(tick.take()),
                )
                .children(named.then(|| author(said.author, stripe, cx)))
                .child(div().flex_1().min_w_0().child(text))
                .children(place.take().map(|place| {
                    div()
                        .flex()
                        .flex_none()
                        .gap_3()
                        .text_color(colors.text_muted)
                        .children(replies.take())
                        .child(place)
                }))
        });
        let rows: Vec<_> = rows.collect();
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
                true => colors.comment_stripe,
                false => colors.surface_app,
            })
            .when(open, |row| {
                row.border_y_1().border_color(colors.border_strong).pb_3()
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
    use crate::CommentTitle;

    vec![
        mock::Mock::component("comment_row", "gallery", || {
            let said = |said: &[(&'static str, &'static str)]| -> Vec<Said> {
                said.iter()
                    .map(|&(author, text)| Said {
                        author: author.into(),
                        text: text.into(),
                    })
                    .collect()
            };
            let long = said(&[
                ("mira", "Does a hold ever get cleared on its own? It looks like it only grows, which the office would notice by noon."),
                ("jonas", "The keeper drops it when the boat leaves."),
            ]);
            let list = div()
                .w(dp(560.))
                .child(CommentTitle::file("hold.rs", "crates/ferry/src/holds", 3))
                .child(CommentRow::new("closed", long.clone(), "53-55"))
                .child(
                    CommentRow::new("striped", said(&[("jonas", "Nothing reads this yet.")]), "60")
                        .stripe(true)
                        .included(false),
                )
                .child(CommentRow::new("open", long, "78").open("The code and its buttons go here"))
                .child(CommentTitle::resolved(2, false, |_, _| {}));
            crate::Gallery::new("CommentRow")
                .section(
                    "A list",
                    [(
                        "A file's title, a row, one left out, an open one and the resolved ones",
                        list.into_any_element(),
                    )],
                )
                .into_any_element()
        })
        .size(700., 420.),
    ]
}

//! The comments on some lines of code, drawn under the last of them: one line until it's open,
//! then everything that was said.

use gpui::{App, Div, ElementId, Pixels, SharedString, Window, div, prelude::*, relative};
use theme::{ActiveTheme, ColorRole, Density, Dp, Typeset, dp};

use crate::{Callback, DiffRow, FadeText, OnClick as _, callback, child_id};

/// One person's comment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    pub author: SharedString,
    pub text: SharedString,
}

impl Said {
    /// The comment on one line, for where that's all there's room for.
    pub(crate) fn in_brief(&self) -> String {
        self.text.split_whitespace().collect::<Vec<_>>().join(" ")
    }
}

/// How wide the names are, in the card and in the list of comments, so what's said lines up.
pub(crate) const AUTHOR: Dp = dp(72.);
pub(crate) const GAP: Dp = dp(10.);

/// The space around the card.
const ABOVE: Dp = dp(4.);
const BELOW: Dp = dp(8.);
pub(crate) const RIGHT: Dp = dp(14.);
pub(crate) const WIDEST: Dp = dp(760.);
const PADDING_X: Dp = dp(12.);
const PADDING_Y: Dp = dp(5.);
const BORDER: Dp = dp(1.);
/// The buttons of one that can still change, and what it's waiting for.
const CHANGES: Dp = dp(170.);

#[derive(IntoElement)]
pub struct CommentCard {
    id: ElementId,
    said: Vec<Said>,
    open: bool,
    current: bool,
    on_click: Option<Callback<()>>,
    on_edit: Option<Callback<()>>,
    on_delete: Option<Callback<()>>,
}

impl CommentCard {
    /// A comment and the replies to it.
    pub fn new(id: impl Into<ElementId>, said: impl IntoIterator<Item = Said>) -> Self {
        Self {
            id: id.into(),
            said: said.into_iter().collect(),
            open: false,
            current: false,
            on_click: None,
            on_edit: None,
            on_delete: None,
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

    /// How tall it is with the space around it, on a page `width` wide. It's the same as what's
    /// drawn, so a page can place what's under it without drawing it.
    pub fn height(&self, width: Pixels, window: &Window, cx: &App) -> Pixels {
        let rem = window.rem_size();
        let density = cx.density();
        let card =
            (width - (DiffRow::CONTENT_START + RIGHT).to_pixels(rem)).min(WIDEST.to_pixels(rem));
        let mut beside = (BORDER + PADDING_X) * 2. + AUTHOR + GAP;
        if self.on_edit.is_some() {
            beside = beside + CHANGES + GAP;
        }
        // A pixel to spare, since layout may round the text's width down.
        let text = card - beside.to_pixels(rem) - window.pixel_snap(BORDER.to_pixels(rem));
        let line = density.body.line_height.to_pixels(rem);
        let rows = self.shown().iter().map(|said| {
            let lines = match self.open {
                true => wrapped_lines(&said.text, text, window, cx),
                false => 1,
            };
            line * lines as f32 + (PADDING_Y * 2.).to_pixels(rem)
        });
        rows.sum::<Pixels>() + (ABOVE + BELOW + BORDER * 2.).to_pixels(rem)
    }

    fn shown(&self) -> &[Said] {
        match self.open {
            true => &self.said,
            false => &self.said[..self.said.len().min(1)],
        }
    }
}

/// How many lines `text` takes in body text when it wraps `width` wide.
fn wrapped_lines(text: &SharedString, width: Pixels, window: &Window, cx: &App) -> usize {
    let theme = cx.theme();
    let mut style = window.text_style();
    style.font_family = theme.fonts.ui.clone();
    style.font_weight = cx.density().body.weight;
    let size = cx.density().body.size.to_pixels(window.rem_size());
    let run = style.to_run(text.len());
    let lines = window
        .text_system()
        .shape_text(text.clone(), size, &[run], Some(width), None)
        .unwrap_or_default();
    lines
        .iter()
        .map(|line| line.wrap_boundaries().len() + 1)
        .sum()
}

/// "2 replies", or nothing when there are none.
pub(crate) fn replies(said: &[Said]) -> Option<String> {
    match said.len() {
        0 | 1 => None,
        2 => Some("1 reply".into()),
        count => Some(format!("{} replies", count - 1)),
    }
}

impl RenderOnce for CommentCard {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let colors = &theme.colors;
        let density: &Density = cx.density();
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
                .justify_end()
                .gap_3()
                .w(CHANGES)
                .text_color(colors.text_muted)
                .child("Not sent")
                .child(action("Edit", self.on_edit.clone()))
                .child(action("Delete", self.on_delete.clone()))
        });
        let mut replies = replies(&self.said).filter(|_| !self.open);
        let open = self.open;
        let shown = self.shown().to_vec();
        let rows = shown.into_iter().enumerate().map(|(index, said)| {
            let stripe = index % 2 == 1;
            let text = match open {
                true => div()
                    .whitespace_normal()
                    .text_color(colors.text_strong)
                    .child(said.text.clone())
                    .into_any_element(),
                false => FadeText::new(said.in_brief())
                    .background(|colors| colors.surface_app)
                    .into_any_element(),
            };
            div()
                .flex()
                .gap(GAP)
                .px(PADDING_X)
                .py(PADDING_Y)
                .when(stripe, |row| row.bg(colors.comment_stripe))
                .child(author(said.author, stripe, cx))
                .child(div().flex_1().min_w_0().child(text))
                .children(changes.take())
                .children(replies.take().map(|replies| {
                    div()
                        .flex_none()
                        .text_color(colors.text_muted)
                        .child(replies)
                }))
        });
        let rows: Vec<_> = rows.collect();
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
                    .w(relative(1.))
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

/// The name before what someone said.
pub(crate) fn author(name: SharedString, stripe: bool, cx: &App) -> impl IntoElement + use<> {
    let background: ColorRole = match stripe {
        true => |colors| colors.comment_stripe,
        false => |colors| colors.surface_app,
    };
    div()
        .flex_none()
        .w(AUTHOR)
        .text_color(cx.theme().colors.text_muted)
        .child(FadeText::new(name).background(background))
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
pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("comment_card", "gallery", || {
            let said = || {
                [
                    ("mira", "The office can end a hold early. Does anything tell the boats waiting behind this one, or do they find out from the timetable the next time it's read?"),
                    ("jonas", "They find out from the timetable."),
                    ("mira", "Good, then this is fine."),
                ]
                .map(|(author, text)| Said {
                    author: author.into(),
                    text: text.into(),
                })
            };
            let unsent = Said {
                author: "You".into(),
                text: "Name the pier here too.\nIt's the first thing the office asks.".into(),
            };
            crate::Gallery::new("CommentCard")
                .section(
                    "Someone else's",
                    [
                        ("Closed", CommentCard::new("closed", said()).into_any_element()),
                        ("Open", CommentCard::new("open", said()).open(true).into_any_element()),
                        ("Being read in the list", CommentCard::new("current", said()).current(true).into_any_element()),
                    ],
                )
                .section(
                    "Your own",
                    [(
                        "Not sent yet",
                        CommentCard::new("unsent", [unsent]).unsent(|_, _| {}, |_, _| {}).into_any_element(),
                    )],
                )
                .into_any_element()
        })
        .size(900., 620.),
    ]
}

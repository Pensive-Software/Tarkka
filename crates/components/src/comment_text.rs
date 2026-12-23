//! What one person said, as cards and lists of comments show it: on one line, or all of it under
//! their name.

use std::{collections::BTreeSet, rc::Rc};

use gpui::{
    AnyElement, App, AvailableSpace, Div, ElementId, FontWeight, Pixels, SharedString, Window,
    canvas, div, prelude::*, size,
};
use markdown::{Document, Holds};
use theme::{ActiveTheme, ColorRole, Dp, IconSize, Typeset, dp};

use crate::{
    Callback, CodeLook, Icon, IconName, MarkdownText, child_id,
    fade_text::{Edge, fade_cut, paint_fade},
    markdown_text::image_name,
    more_line::MoreLine,
    prose::Prose,
};

/// How many lines of a long comment show at first, and the fewest worth hiding.
const SHOWN: f32 = 12.;
const HIDDEN: f32 = 6.;
/// The space over someone's name and under what they said.
const ABOVE: Dp = dp(7.);
const BELOW: Dp = dp(8.);
const TITLE: Dp = dp(2.);
const OVERHANG: Dp = dp(2.);

/// One person's comment.
#[derive(Clone)]
pub struct Said {
    author: SharedString,
    text: Rc<Document>,
    look: Rc<[CodeLook]>,
    turned: BTreeSet<Part>,
}

/// A part of a comment that opens and closes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Part {
    /// What's past the start of a long one.
    Rest,
    /// The section with this index in its document.
    Section(usize),
}

impl Said {
    pub fn new(author: impl Into<SharedString>, text: Rc<Document>) -> Self {
        Self {
            author: author.into(),
            text,
            look: Rc::default(),
            turned: BTreeSet::new(),
        }
    }

    /// The colors and changed lines of each block of code in it.
    pub fn look(mut self, look: Rc<[CodeLook]>) -> Self {
        self.look = look;
        self
    }

    /// The parts someone opened or closed.
    pub fn turned(mut self, turned: BTreeSet<Part>) -> Self {
        self.turned = turned;
        self
    }

    /// The start of it on one line, after its author's name when it's `named`.
    pub(crate) fn brief(&self, id: ElementId, named: bool, background: ColorRole, cx: &App) -> Div {
        let brief = self.text.brief();
        let colors = &cx.theme().colors;
        let name = named.then(|| {
            div()
                .flex_none()
                .max_w(dp(160.))
                .overflow_hidden()
                .child(self.name(cx))
        });
        let holds = brief.holds.map(|holds| {
            let (icon, words) = match &holds {
                Holds::Suggestion => (IconName::FileDiff, "Suggested change"),
                Holds::Code => (IconName::FileCode, "Code"),
                Holds::Table => (IconName::Rows3, "Table"),
                Holds::Image(alt) => (IconName::FileImage, image_name(alt)),
            };
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap_1()
                .text_color(colors.text_muted)
                .child(
                    Icon::new(icon)
                        .size(IconSize::Small)
                        .color(colors.text_muted),
                )
                .child(SharedString::from(words.to_string()))
        });
        div()
            .flex()
            .items_center()
            .gap_2()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .whitespace_nowrap()
            .children(name)
            .children(holds)
            .child(
                div().flex().flex_1().min_w_0().overflow_hidden().child(
                    div()
                        .relative()
                        .flex_none()
                        .child(Prose::new(id, brief.text).on_one_line())
                        .child(fade_cut(background, cx)),
                ),
            )
    }

    fn name(&self, cx: &App) -> Div {
        div()
            // Room for a letter that starts left of where it's placed, such as a "j".
            .pl(OVERHANG)
            .ml(-OVERHANG)
            .typeset(cx.density().small)
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(cx.theme().colors.text_strong)
            .child(self.author.clone())
    }
}

/// All of what someone said, under a line with their name.
#[derive(IntoElement)]
pub(crate) struct SaidInFull {
    id: ElementId,
    said: Said,
    width: Pixels,
    left: Dp,
    right: Dp,
    background: ColorRole,
    before: Option<AnyElement>,
    after: Option<AnyElement>,
    on_turn: Option<Callback<Part>>,
}

impl SaidInFull {
    /// In a space `width` wide, `padding` of which is on its left and right.
    pub fn new(id: ElementId, said: Said, width: Pixels, padding: (Dp, Dp)) -> Self {
        Self {
            id,
            said,
            width,
            left: padding.0,
            right: padding.1,
            background: |colors| colors.surface_app,
            before: None,
            after: None,
            on_turn: None,
        }
    }

    /// Fills it, for every other one.
    pub fn stripe(mut self) -> Self {
        self.background = |colors| colors.surface_panel;
        self
    }

    /// Goes left of the name, in the padding.
    pub fn before(mut self, before: Option<AnyElement>) -> Self {
        self.before = before;
        self
    }

    /// Goes at the right of the line with the name.
    pub fn after(mut self, after: Option<AnyElement>) -> Self {
        self.after = after;
        self
    }

    /// Called with a part that was clicked.
    pub fn on_turn(mut self, handler: Option<Callback<Part>>) -> Self {
        self.on_turn = handler;
        self
    }

    fn text(&self, width: Pixels) -> MarkdownText {
        let said = &self.said;
        let sections = said.turned.iter().filter_map(|part| match part {
            Part::Section(index) => Some(*index),
            Part::Rest => None,
        });
        let text = MarkdownText::new(child_id(&self.id, "text"), said.text.clone(), width)
            .look(said.look.clone())
            .turned(sections);
        match self.on_turn.clone() {
            Some(turn) => text.on_section(Rc::new(move |section, window, cx| {
                turn(Part::Section(section), window, cx)
            })),
            None => text,
        }
    }
}

impl RenderOnce for SaidInFull {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let rem = window.rem_size();
        let line = cx.density().body.line_height.to_pixels(rem);
        let width = self.width - (self.left + self.right).to_pixels(rem);
        let space = size(AvailableSpace::Definite(width), AvailableSpace::MinContent);
        let text = div()
            .text_color(cx.theme().colors.text)
            .child(self.text(width));
        let mut text = text.into_any_element();
        let height = text.layout_as_root(space, window, cx).height;
        let hidden = (height / line - SHOWN).round();
        let long = hidden >= HIDDEN;
        let open = self.said.turned.contains(&Part::Rest);
        let folded = long && !open;
        let more = long.then(|| {
            let label = match open {
                true => "Show less".to_string(),
                false => format!("Show {hidden} more lines"),
            };
            let line = MoreLine::new(child_id(&self.id, "more"), label);
            match self.on_turn.clone() {
                Some(turn) => line.on_click(move |window, cx| turn(Part::Rest, window, cx)),
                None => line,
            }
        });
        let background = (self.background)(&cx.theme().colors);
        // It's already laid out, to know how tall it is.
        let text = canvas(
            move |bounds, window, cx| {
                text.prepaint_at(bounds.origin, window, cx);
                text
            },
            move |bounds, mut text, window, cx| {
                text.paint(window, cx);
                if folded {
                    paint_fade(bounds, Edge::Bottom, background, window);
                }
            },
        );
        let text = div().overflow_hidden().child(text.w(width).h(if folded {
            line * SHOWN
        } else {
            height
        }));
        let colors = &cx.theme().colors;
        let title = div()
            .flex()
            .items_center()
            .gap_2()
            .h(cx.density().small.line_height + TITLE)
            .mb(TITLE)
            .whitespace_nowrap()
            .typeset(cx.density().small)
            .text_color(colors.text_faint)
            .child(self.said.name(cx).flex_1().min_w_0().overflow_hidden())
            .children(self.after);
        div()
            .relative()
            .w_full()
            .pt(ABOVE)
            .pb(BELOW)
            .bg(background)
            .text_color(colors.text)
            .children(
                self.before
                    .map(|before| div().absolute().top(ABOVE).left_0().child(before)),
            )
            .child(div().pl(self.left).pr(self.right).child(title).child(text))
            .children(more.map(|more| {
                div()
                    .when_else(open, |more| more.pt(BELOW), |more| more.pt(TITLE))
                    .child(more)
            }))
    }
}

//! What people said to each other about one thing: the start of it on one line, or all of it once
//! it's open. What it's drawn in decides where it goes and what's around it.

use std::rc::Rc;

use gpui::{AnyElement, App, Div, ElementId, Pixels, SharedString, Window, div, prelude::*};
use theme::{ActiveTheme, ColorRole, Dp, IconSize, Typeset, dp};

use self::offers::{Look, Offers};
use crate::{
    Avatar, Callback, Icon, Part, Said, Tone, child_id,
    comment_text::{BESIDE, SaidInFull, after_name, replies},
    natural_width,
};

/// Under the buttons that go below everything that was said.
const BELOW: Dp = dp(8.);
/// On a narrower one, words over the end of a closed one's line would leave too little of it.
const WIDE: Dp = dp(430.);

#[derive(IntoElement)]
pub struct Thread {
    id: ElementId,
    said: Vec<Said>,
    width: Pixels,
    spacing: Spacing,
    open: bool,
    named: bool,
    counts_replies: bool,
    behind: ColorRole,
    before: Option<AnyElement>,
    mark: Option<(Icon, &'static str)>,
    end: Option<AnyElement>,
    actions: Option<Actions>,
    offers: Vec<Offer>,
    problem: Option<SharedString>,
    on_turn: Option<Callback<(usize, Part)>>,
}

/// Draws them, which happens twice where they have to be measured first.
type Actions = Rc<dyn Fn(&App) -> AnyElement>;

/// The space around what was said.
#[derive(Clone, Copy)]
pub(crate) struct Spacing {
    pub left: Dp,
    pub right: Dp,
    /// Over and under the one line of a closed one.
    pub line: Dp,
    /// Between the text on that line and what's after it.
    pub after_text: Dp,
}

impl Thread {
    /// A comment and the replies to it, in a space `width` wide.
    pub fn new(
        id: impl Into<ElementId>,
        said: impl IntoIterator<Item = Said>,
        width: Pixels,
    ) -> Self {
        Self {
            id: id.into(),
            said: said.into_iter().collect(),
            width,
            spacing: ThreadCard::SPACING,
            open: false,
            named: true,
            counts_replies: true,
            behind: |colors| colors.surface_app,
            before: None,
            mark: None,
            end: None,
            actions: None,
            offers: Vec::new(),
            problem: None,
            on_turn: None,
        }
    }

    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    /// Says after the first name what they did, or where.
    pub fn mark(mut self, icon: Icon, words: &'static str) -> Self {
        self.mark = Some((icon, words));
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

    /// Says under everything why it isn't where it should be. A closed one only shows that
    /// something is wrong.
    pub(crate) fn problem(mut self, problem: impl Into<SharedString>) -> Self {
        self.problem = Some(problem.into());
        self
    }

    pub(crate) fn width(mut self, width: Pixels) -> Self {
        self.width = width;
        self
    }

    pub(crate) fn spacing(mut self, spacing: Spacing) -> Self {
        self.spacing = spacing;
        self
    }

    /// Whether its one line starts with who said it.
    pub(crate) fn named(mut self, named: bool) -> Self {
        self.named = named;
        self
    }

    /// Whether its one line says who replied and how many times.
    pub(crate) fn counts_replies(mut self, counts: bool) -> Self {
        self.counts_replies = counts;
        self
    }

    /// The color behind a closed one, which its text fades into.
    pub(crate) fn behind(mut self, behind: ColorRole) -> Self {
        self.behind = behind;
        self
    }

    /// Goes left of the first line, in the padding.
    pub(crate) fn before(mut self, before: impl IntoElement) -> Self {
        self.before = Some(before.into_any_element());
        self
    }

    /// Goes at the right of the first line.
    pub(crate) fn end(mut self, end: impl IntoElement) -> Self {
        self.end = Some(end.into_any_element());
        self
    }

    /// What can be done with an open one, at the right of the first name, or under everything where
    /// there's no room for it there.
    pub(crate) fn actions<E: IntoElement>(mut self, actions: impl Fn(&App) -> E + 'static) -> Self {
        self.actions = Some(Rc::new(move |cx| actions(cx).into_any_element()));
        self
    }

    /// What can be done with it while the pointer is on it. They stay in view once there's a
    /// [`Self::problem`]. Where they don't fit beside the first name, they turn into icons.
    pub(crate) fn offers(mut self, offers: Vec<Offer>) -> Self {
        self.offers = offers;
        self
    }

    fn take_offers(&mut self) -> Offers {
        Offers {
            all: std::mem::take(&mut self.offers),
            stay: self.problem.is_some(),
        }
    }

    fn fits_beside_name(
        &self,
        beside: impl IntoIterator<Item = AnyElement>,
        window: &mut Window,
        cx: &mut App,
    ) -> bool {
        let first = self.said.first();
        let mark = self.mark.clone();
        let line = div()
            .flex()
            .gap_2()
            .children(first.map(|said| said.titled(cx)))
            .children(mark.map(|(icon, words)| after_name(icon, words, cx)))
            // The space that keeps what's after it at the right.
            .child(div())
            .children(first.and_then(|said| said.aged(cx)))
            .children(beside);
        let padding = (self.spacing.left + self.spacing.right).to_pixels(window.rem_size());
        natural_width(line, window, cx) <= self.width - padding
    }

    fn on_one_line(mut self, window: &Window, cx: &App) -> Div {
        let offers = self.take_offers();
        let look = match self.width < WIDE.to_pixels(window.rem_size()) {
            true => Look::Icons,
            false => Look::Words,
        };
        let offers =
            (!offers.is_empty()).then(|| offers.draw_over(&self.id, look, self.behind, cx));
        let Spacing {
            left,
            right,
            line,
            after_text,
        } = self.spacing;
        let brief = self.said.first().map(|said| {
            let id = child_id(&self.id, "brief");
            let brief = said.brief(id, self.named, self.behind, cx);
            brief.relative().children(offers)
        });
        let mark = self.mark.map(|(icon, words)| after_name(icon, words, cx));
        let age = self.said.first().and_then(|said| said.aged(cx));
        let problem = (self.problem.as_ref()).and_then(|_| problem_icon(cx));
        let counted = self.counts_replies.then_some(&*self.said);
        let replies = counted.and_then(|said| replies(said, cx));
        let after: Vec<_> = [mark, replies, age]
            .into_iter()
            .flatten()
            .map(IntoElement::into_any_element)
            .chain(problem.map(IntoElement::into_any_element))
            .chain(self.end)
            .collect();
        div()
            .relative()
            .flex()
            .items_center()
            .gap(after_text)
            .pl(left)
            .pr(right)
            .py(line)
            .children(self.before.map(|before| {
                div()
                    .absolute()
                    .left_0()
                    .top(line)
                    .flex()
                    .items_center()
                    .h(cx.density().body.line_height)
                    .child(before)
            }))
            .children(brief)
            .when(!after.is_empty(), |line| {
                line.child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap_3()
                        .children(after),
                )
            })
    }

    fn in_full(mut self, window: &mut Window, cx: &mut App) -> Div {
        let offers = self.take_offers();
        let actions = self.actions.take();
        let draw = |look, cx: &App| {
            let offers = (!offers.is_empty()).then(|| offers.draw(&self.id, look));
            let offers = offers.map(IntoElement::into_any_element);
            let actions = actions.as_ref().map(|actions| actions(cx));
            offers.into_iter().chain(actions).collect::<Vec<_>>()
        };
        let words = draw(Look::Words, cx);
        let fits = words.is_empty() || self.fits_beside_name(words, window, cx);
        let (mut beside, below) = match (fits, offers.is_empty()) {
            (true, _) => (draw(Look::Words, cx), Vec::new()),
            (false, false) => (draw(Look::Icons, cx), Vec::new()),
            (false, true) => (Vec::new(), draw(Look::Words, cx)),
        };
        let Spacing { left, right, .. } = self.spacing;
        // These go with the first comment only.
        let mut before = self.before;
        let mut mark =
            (self.mark).map(|(icon, words)| after_name(icon, words, cx).into_any_element());
        let mut end = self.end;
        let is_striped = |index: usize| index % 2 == 1;
        let after_stripe = self.said.len().checked_sub(1).is_some_and(is_striped);
        let said = self.said.into_iter().enumerate();
        let said = said.map(|(index, said)| {
            let id = child_id(&self.id, index.to_string());
            SaidInFull::new(id, said, self.width, (left, right))
                .when(is_striped(index), SaidInFull::stripe)
                .before(before.take())
                .beside(mark.take())
                .actions(std::mem::take(&mut beside))
                .after(end.take())
                .on_turn(turns(&self.on_turn, index))
        });
        let below =
            (!below.is_empty()).then(|| div().flex().pl(left).pr(right).pb(BELOW).children(below));
        let problem = self.problem.map(|problem| {
            div()
                .debug_selector(|| "thread-problem".into())
                .flex()
                .gap_2()
                // In line with the text over it.
                .pl(left + Avatar::SIZE + BESIDE)
                .pr(right)
                .when(after_stripe, |problem| problem.pt(BELOW))
                .pb(BELOW)
                .typeset(cx.density().small)
                .text_color(cx.theme().colors.diff_removed)
                .whitespace_normal()
                .children(problem_icon(cx))
                .child(div().flex_1().min_w_0().child(problem))
        });
        div().children(said).children(problem).children(below)
    }
}

fn problem_icon(cx: &App) -> Option<Div> {
    let icon = Tone::Error.icon(IconSize::Medium, &cx.theme().colors)?;
    let line = cx.density().small.line_height;
    Some(div().flex().flex_none().items_center().h(line).child(icon))
}

/// The handler for the comment at `index`.
fn turns(handler: &Option<Callback<(usize, Part)>>, index: usize) -> Option<Callback<Part>> {
    let handler = handler.clone()?;
    Some(Rc::new(move |part, window, cx| {
        handler((index, part), window, cx)
    }))
}

impl RenderOnce for Thread {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        match self.open {
            true => self.in_full(window, cx),
            false => self.on_one_line(window, cx),
        }
    }
}

mod card;
mod fold;
mod offers;
mod row;
pub use card::ThreadCard;
pub(crate) use card::edge;
pub use fold::ThreadFold;
pub(crate) use offers::Offer;
pub use row::ThreadRow;

#[cfg(feature = "mocks")]
mod mocks;
#[cfg(feature = "mocks")]
pub(crate) use mocks::{mocks, said};

//! What one person said, as cards and lists of comments show it: on one line, or all of it under
//! their picture and name.

use std::{collections::BTreeSet, rc::Rc};

use gpui::{
    AnyElement, App, AvailableSpace, Div, ElementId, FontWeight, Pixels, SharedString, Window,
    canvas, div, prelude::*, size,
};
use markdown::{Document, Holds};
use theme::{ActiveTheme, ColorRole, Dp, IconSize, Typeset, dp};

use crate::{
    Avatar, Callback, CodeLook, Icon, IconName, Images, MarkdownText, Tone, callback, child_id,
    fade_text::{Edge, fade_cut, paint_fade},
    height_at,
    markdown_text::image_name,
    more_line::MoreLine,
    natural_width,
    outcome::fade_in,
    prose::Prose,
    thread::{Look, Offer, Offers},
};

/// How many lines of a long comment show at first, and the fewest worth hiding.
const SHOWN: f32 = 12.;
const HIDDEN: f32 = 6.;
/// The space over someone's name and under what they said.
const ABOVE: Dp = dp(7.);
const BELOW: Dp = dp(8.);
const TITLE: Dp = dp(2.);
const OVERHANG: Dp = dp(2.);
/// Between someone's picture and their name.
pub(crate) const BESIDE: Dp = dp(8.);
/// How many of the people who replied have their picture shown.
const FACES: usize = 3;

/// One person's comment.
#[derive(Clone)]
pub struct Said {
    author: SharedString,
    text: Rc<Document>,
    look: Rc<[CodeLook]>,
    images: Option<Rc<dyn Images>>,
    turned: BTreeSet<Part>,
    age: Option<SharedString>,
    success: Option<&'static str>,
    offers: Vec<Offer>,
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
            images: None,
            turned: BTreeSet::new(),
            age: None,
            success: None,
            offers: Vec::new(),
        }
    }

    /// Adds a button to change this comment. The buttons of a thread only show while the pointer is
    /// over the thread, but the buttons of a comment always show.
    pub fn on_edit(self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.offer("Edit", IconName::Pencil, handler)
    }

    pub fn on_delete(self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.offer("Delete", IconName::Trash2, handler)
    }

    fn offer(
        mut self,
        label: &'static str,
        icon: IconName,
        handler: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        self.offers.push(Offer {
            label,
            icon,
            always_icon: false,
            handler: callback(handler),
        });
        self
    }

    /// How long ago it was said, such as `2h`.
    pub fn age(mut self, age: impl Into<SharedString>) -> Self {
        self.age = Some(age.into());
        self
    }

    /// Says that something just worked, such as `Reply sent`, where [`Self::age`] would be.
    pub fn success(mut self, words: &'static str) -> Self {
        self.success = Some(words);
        self
    }

    /// The colors and changed lines of each block of code in it.
    pub fn look(mut self, look: Rc<[CodeLook]>) -> Self {
        self.look = look;
        self
    }

    /// Where its images come from.
    pub fn images(mut self, images: Option<Rc<dyn Images>>) -> Self {
        self.images = images;
        self
    }

    pub(crate) fn author(&self) -> SharedString {
        self.author.clone()
    }

    /// The parts someone opened or closed.
    pub fn turned(mut self, turned: BTreeSet<Part>) -> Self {
        self.turned = turned;
        self
    }

    /// The start of it on one line, after its author's picture and name when it's `named`.
    pub(crate) fn brief(&self, id: ElementId, named: bool, background: ColorRole, cx: &App) -> Div {
        let brief = self.text.brief();
        let colors = &cx.theme().colors;
        let picture = named.then(|| self.picture(cx.density().body.line_height));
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
        let words = div()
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
            );
        div()
            .flex()
            .flex_1()
            .min_w_0()
            .gap(BESIDE)
            .children(picture)
            .child(words)
    }

    /// Their picture, centered on a line that may be shorter than it is.
    fn picture(&self, line: Dp) -> Div {
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(line)
            .child(Avatar::new(self.author.clone()))
    }

    pub(crate) fn aged(&self, cx: &App) -> Option<Div> {
        let age = div()
            .flex_none()
            .typeset(cx.density().small)
            .text_color(cx.theme().colors.text_faint);
        Some(age.child(self.age.clone()?))
    }

    /// The picture and the name, as they start the line over what was said.
    pub(crate) fn titled(&self, cx: &App) -> Div {
        div()
            .flex()
            .gap(BESIDE)
            .child(div().w(Avatar::SIZE))
            .child(self.name(cx))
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

/// What goes right after someone's name to say what they did, or where.
pub(crate) fn after_name(icon: Icon, words: &'static str, cx: &App) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap_1p5()
        .typeset(cx.density().small)
        .text_color(cx.theme().colors.text_muted)
        .child(icon)
        .child(words)
}

pub(crate) fn resolved(cx: &App) -> Option<Div> {
    succeeded("Resolved", cx)
}

fn succeeded(words: &'static str, cx: &App) -> Option<Div> {
    let icon = Tone::Success.icon(IconSize::Medium, &cx.theme().colors)?;
    Some(after_name(icon, words, cx))
}

/// Who replied to the first of `said` and how many times, or nothing when nobody has.
pub(crate) fn replies(said: &[Said], cx: &App) -> Option<Div> {
    let replies = said.get(1..).filter(|replies| !replies.is_empty())?;
    let mut people: Vec<&SharedString> = Vec::new();
    for reply in replies {
        if !people.contains(&&reply.author) {
            people.push(&reply.author);
        }
    }
    let faces = people.into_iter().take(FACES);
    let faces = faces.map(|person| Avatar::new(person.clone()).small());
    let count = match replies.len() {
        1 => "1 reply".to_string(),
        count => format!("{count} replies"),
    };
    let replies = div()
        .flex()
        .flex_none()
        .items_center()
        .gap(dp(3.))
        .h(cx.density().body.line_height)
        .text_color(cx.theme().colors.text_muted)
        .children(faces)
        .child(div().ml(dp(4.)).child(count));
    Some(replies)
}

/// All of what someone said, beside their picture and under a line with their name.
#[derive(IntoElement)]
pub(crate) struct SaidInFull {
    id: ElementId,
    said: Said,
    width: Pixels,
    left: Dp,
    right: Dp,
    background: ColorRole,
    before: Option<AnyElement>,
    beside: Option<AnyElement>,
    actions: Vec<AnyElement>,
    after: Option<AnyElement>,
    on_turn: Option<Callback<Part>>,
}

impl SaidInFull {
    /// In a space `width` wide, `padding` of which is left of the picture and right of the text.
    pub fn new(id: ElementId, said: Said, width: Pixels, padding: (Dp, Dp)) -> Self {
        Self {
            id,
            said,
            width,
            left: padding.0,
            right: padding.1,
            background: |colors| colors.surface_app,
            before: None,
            beside: None,
            actions: Vec::new(),
            after: None,
            on_turn: None,
        }
    }

    /// Fills it, for every other one.
    pub fn stripe(mut self) -> Self {
        self.background = |colors| colors.surface_panel;
        self
    }

    /// Goes left of the picture, in the padding.
    pub fn before(mut self, before: Option<AnyElement>) -> Self {
        self.before = before;
        self
    }

    /// Goes right after the name.
    pub fn beside(mut self, beside: Option<AnyElement>) -> Self {
        self.beside = beside;
        self
    }

    /// Go at the right of the line with the name, before how long ago it was said.
    pub fn actions(mut self, actions: Vec<AnyElement>) -> Self {
        self.actions = actions;
        self
    }

    /// Goes at the end of that line.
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
            .images(said.images.clone())
            .turned(sections);
        match self.on_turn.clone() {
            Some(turn) => text.on_section(Rc::new(move |section, window, cx| {
                turn(Part::Section(section), window, cx)
            })),
            None => text,
        }
    }
}

impl SaidInFull {
    /// The person's own buttons, as words where those fit beside the name, and otherwise as icons.
    fn offers(&mut self, window: &mut Window, cx: &mut App) -> Option<Div> {
        let offers = Offers {
            all: std::mem::take(&mut self.said.offers),
            stay: true,
        };
        if offers.is_empty() {
            return None;
        }
        let line = self
            .said
            .titled(cx)
            .child(div())
            .children(self.said.aged(cx))
            .child(offers.draw(&self.id, Look::Words));
        let room = self.width - (self.left + self.right).to_pixels(window.rem_size());
        let look = match natural_width(line, window, cx) <= room {
            true => Look::Words,
            false => Look::Icons,
        };
        Some(offers.draw(&self.id, look))
    }
}

impl SaidInFull {
    /// How many lines folding it hides, when it's long enough for that. Its text is `width` wide and all
    /// of it `height` tall. A few words over a screenshot aren't long, so its images don't count.
    fn hidden_lines(
        &self,
        width: Pixels,
        height: Pixels,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<f32> {
        let words = match self.said.text.images().is_empty() {
            true => height,
            false => height_at(width, self.text(width).only_words(), window, cx),
        };
        let line = cx.density().body.line_height.to_pixels(window.rem_size());
        let hidden = (words / line - SHOWN).round();
        (hidden >= HIDDEN).then_some(hidden)
    }

    /// How tall a long one is while it's folded: its first lines, and the images between them.
    fn folded_height(&self, width: Pixels, window: &mut Window, cx: &mut App) -> Pixels {
        let lines = SHOWN * cx.density().body.line_height.to_pixels(window.rem_size());
        let start = |images| self.text(width).small_images().before_image(images);
        let mut images = 0;
        let mut words = height_at(width, start(images).only_words(), window, cx);
        while words < lines {
            images += 1;
            words = height_at(width, start(images).only_words(), window, cx);
        }
        lines + height_at(width, start(images), window, cx) - words
    }
}

impl RenderOnce for SaidInFull {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let offers = self.offers(window, cx);
        let rem = window.rem_size();
        let left = self.left + Avatar::SIZE + BESIDE;
        let width = self.width - (left + self.right).to_pixels(rem);
        let space = size(AvailableSpace::Definite(width), AvailableSpace::MinContent);
        let color = cx.theme().colors.text;
        let laid_out = |text: MarkdownText, window: &mut Window, cx: &mut App| {
            let mut text = div().text_color(color).child(text).into_any_element();
            let height = text.layout_as_root(space, window, cx).height;
            (text, height)
        };
        let (mut text, mut height) = laid_out(self.text(width), window, cx);
        let hidden = self.hidden_lines(width, height, window, cx);
        let open = self.said.turned.contains(&Part::Rest);
        let folded = hidden.is_some() && !open;
        if folded {
            (text, _) = laid_out(self.text(width).small_images(), window, cx);
            height = self.folded_height(width, window, cx);
        }
        let more = hidden.map(|hidden| {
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
        let text = div().overflow_hidden().child(text.w(width).h(height));
        let colors = &cx.theme().colors;
        let title_height = cx.density().small.line_height + TITLE;
        let success = self.said.success.and_then(|words| succeeded(words, cx));
        let success = success.map(|it| fade_in(child_id(&self.id, "success"), it));
        let title = div()
            .flex()
            .items_center()
            .gap_2()
            .h(title_height)
            .mb(TITLE)
            .whitespace_nowrap()
            .typeset(cx.density().small)
            .text_color(colors.text_faint)
            .child(self.said.name(cx).min_w_0().overflow_hidden())
            .children(self.beside)
            .child(div().flex_1())
            .children(self.actions)
            .children(success.or_else(|| Some(self.said.aged(cx)?.into_any_element())))
            .children(offers)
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
            .child(
                self.said
                    .picture(title_height)
                    .absolute()
                    .top(ABOVE)
                    .left(self.left),
            )
            .child(div().pl(left).pr(self.right).child(title).child(text))
            .children(more.map(|more| {
                div()
                    .when_else(open, |more| more.pt(BELOW), |more| more.pt(TITLE))
                    .child(more)
            }))
    }
}

#[cfg(test)]
mod tests;

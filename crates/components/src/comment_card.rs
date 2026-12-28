//! The comments on some lines of code, drawn under the last of them: one line until it's open,
//! then everything that was said.

use gpui::{App, Div, ElementId, Pixels, SharedString, Window, div, prelude::*};
use theme::{ActiveTheme, Dp, IconSize, Typeset, dp};

use crate::{
    Button, ButtonStyle, Callback, DiffRow, Icon, IconName, Part, ReplyBox, Said, Spinner, Thread,
    ThreadCard, callback, child_id, comment_text::resolved, height_at, thread::Offer,
};

/// The space around the card.
const ABOVE: Dp = dp(4.);
const BELOW: Dp = dp(8.);
const REPLY_BOX_PADDING: Dp = dp(12.);
pub(crate) const RIGHT: Dp = dp(14.);
pub(crate) const WIDEST: Dp = dp(760.);

#[derive(IntoElement)]
pub struct CommentCard {
    id: ElementId,
    thread: Thread,
    width: Pixels,
    current: bool,
    on_click: Option<Callback<()>>,
    open: bool,
    beside: Beside,
    on_file: bool,
    offers: Vec<Offer>,
    reply_box: Option<ReplyBox>,
}

/// What a card says about its comment beside the name, and offers to do with it there.
#[derive(Clone, Default)]
struct Beside {
    /// In the order they show, each with its label.
    actions: Vec<(&'static str, Callback<()>)>,
    not_sent: bool,
    saving: bool,
    resolved: bool,
}

impl CommentCard {
    /// A comment and the replies to it, on a page `width` wide.
    pub fn new(
        id: impl Into<ElementId>,
        said: impl IntoIterator<Item = Said>,
        width: Pixels,
    ) -> Self {
        let id = id.into();
        Self {
            thread: Thread::new(id.clone(), said, width),
            id,
            width,
            current: false,
            on_click: None,
            open: false,
            beside: Beside::default(),
            on_file: false,
            offers: Vec::new(),
            reply_box: None,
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

    /// Offers to change it, for one of your own.
    pub fn on_edit(self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.action("Edit", handler)
    }

    pub fn on_delete(self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.action("Delete", handler)
    }

    /// Offers what can help with its [`Self::problem`].
    pub fn on_fix(
        self,
        label: &'static str,
        handler: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        self.action(label, handler)
    }

    /// Adds a Reply button to a thread, which shows while the pointer is on the thread.
    pub fn on_reply(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.offers.push(Offer {
            label: "Reply",
            icon: IconName::Reply,
            always_icon: false,
            handler: callback(handler),
        });
        self
    }

    /// Adds a Resolve button to a thread, which shows while the pointer is on the thread.
    pub fn on_resolve(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.offers.push(Offer {
            label: "Resolve",
            icon: IconName::Check,
            always_icon: true,
            handler: callback(handler),
        });
        self
    }

    /// Puts a box for writing a reply at the end of the thread.
    pub fn reply_box(mut self, reply_box: ReplyBox) -> Self {
        self.reply_box = Some(reply_box);
        self
    }

    /// Adds a Reopen button to a thread that's [`Self::resolved`], which shows while the pointer is
    /// on the thread.
    pub fn on_reopen(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.offers.push(Offer {
            label: "Reopen",
            icon: IconName::RotateCcw,
            always_icon: false,
            handler: callback(handler),
        });
        self
    }

    /// They show in the order they're added.
    fn action(
        mut self,
        label: &'static str,
        handler: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        self.beside.actions.push((label, callback(handler)));
        self
    }

    /// Says that it isn't sent yet, for one of your own where it can be.
    pub fn not_sent(mut self) -> Self {
        self.beside.not_sent = true;
        self
    }

    /// Says that nothing is left to do about it.
    pub fn resolved(mut self) -> Self {
        self.beside.resolved = true;
        self
    }

    /// Says that it's on its way to where it's kept.
    pub fn saving(mut self) -> Self {
        self.beside.saving = true;
        self
    }

    /// Says why it isn't where it should be.
    pub fn problem(mut self, problem: impl Into<SharedString>) -> Self {
        self.thread = self.thread.problem(problem);
        self
    }

    /// Says that it's on the whole file, for one that isn't under a line.
    pub fn on_file(mut self, on_file: bool) -> Self {
        self.on_file = on_file;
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

    /// How tall it is with the space around it, so a page can place what's under it without
    /// drawing it. Only for while a view draws.
    pub fn height(self, window: &mut Window, cx: &mut App) -> Pixels {
        height_at(self.width, self, window, cx)
    }
}

/// How wide a card under some lines is, on a page `width` wide.
fn card_width(width: Pixels, window: &Window) -> Pixels {
    let rem = window.rem_size();
    let room = width - (DiffRow::CONTENT_START + RIGHT).to_pixels(rem);
    room.min(WIDEST.to_pixels(rem))
}

/// The same inside its border.
pub(crate) fn width_inside(width: Pixels, window: &Window) -> Pixels {
    card_width(width, window) - (ThreadCard::BORDER * 2.).to_pixels(window.rem_size())
}

impl Beside {
    fn is_empty(&self) -> bool {
        self.actions.is_empty() && !self.not_sent && !self.saving && !self.resolved
    }

    fn draw(&self, id: &ElementId, cx: &App) -> Div {
        let not_sent = self.not_sent;
        let not_sent =
            not_sent.then(|| div().debug_selector(|| "not-sent".into()).child("Not sent"));
        let saving = self.saving.then(|| {
            div()
                .debug_selector(|| "saving".into())
                .flex()
                .items_center()
                .gap_2()
                .child(Spinner::new(child_id(id, "saving")))
                .child("Saving")
        });
        let actions = self.actions.iter().cloned().map(|(label, handler)| {
            Button::new(child_id(id, label), label)
                .style(ButtonStyle::Quiet)
                .small()
                .on_click(move |window, cx| handler((), window, cx))
        });
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .typeset(cx.density().small)
            .text_color(cx.theme().colors.text_muted)
            .children(not_sent)
            .children(saving)
            .children(self.resolved.then(|| resolved(cx)).flatten())
            .children(actions)
    }
}

impl RenderOnce for CommentCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (theme, rem) = (cx.theme(), window.rem_size());
        let Self {
            id,
            thread,
            open,
            beside,
            ..
        } = self;
        let reply_box = self.reply_box.map(|reply_box| {
            let width = width_inside(self.width, window) - (REPLY_BOX_PADDING * 2.).to_pixels(rem);
            let reply_box = reply_box.width(width);
            div()
                .p(REPLY_BOX_PADDING)
                .child(reply_box)
                .into_any_element()
        });
        let thread = thread
            .open(open)
            .offers(self.offers)
            .counts_replies(!beside.resolved)
            .width(card_width(self.width, window))
            .when(self.on_file, |thread| {
                let icon = Icon::new(IconName::FileText)
                    .size(IconSize::Medium)
                    .color(theme.colors.text_muted);
                thread.mark(icon, "on the whole file")
            })
            .when(!beside.is_empty(), |thread| match open {
                true => thread.actions(move |cx| beside.draw(&id, cx)),
                false => thread.end(beside.draw(&id, cx)),
            });
        div()
            .pt(ABOVE)
            .pb(BELOW)
            .pl(DiffRow::CONTENT_START)
            .pr(RIGHT)
            .font_family(theme.fonts.ui.clone())
            .child(
                div()
                    .debug_selector(|| "comment-card".into())
                    .max_w(WIDEST)
                    .child(
                        ThreadCard::new(thread)
                            .current(self.current)
                            .rows(reply_box)
                            .when_some(self.on_click, |card, handler| {
                                card.on_click(move |window, cx| handler((), window, cx))
                            }),
                    ),
            )
    }
}

#[cfg(feature = "mocks")]
mod mocks;
#[cfg(feature = "mocks")]
pub(crate) use mocks::mocks;

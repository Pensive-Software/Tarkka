//! Where a review of a pull request is written and sent: the verdict, a summary, and what goes with
//! it or stands in its way.

use std::rc::Rc;

use gpui::{AnyElement, App, ElementId, Pixels, SharedString, Size, Window, div, prelude::*};
use theme::{ActiveTheme, ColorRole, Typeset};

use crate::{
    Button, ButtonStyle, Callback, IconName, ReviewMark, SegmentedControl, callback, child_id,
    form_panel::{FormLine, FormPanel, clicks},
    text_area::text_area,
};

struct Choice {
    mark: ReviewMark,
    name: &'static str,
    /// What it goes by in little room, without its icon.
    short: &'static str,
    /// What the button that sends it says.
    sends: &'static str,
}

/// In the order they're offered.
const CHOICES: [Choice; 3] = [
    Choice {
        mark: ReviewMark::Commented,
        name: "Comment",
        short: "Comment",
        sends: "Send comments",
    },
    Choice {
        mark: ReviewMark::Approved,
        name: "Approve",
        short: "Approve",
        sends: "Approve",
    },
    Choice {
        mark: ReviewMark::ChangesRequested,
        name: "Ask for changes",
        short: "Changes",
        sends: "Ask for changes",
    },
];

#[derive(IntoElement)]
pub struct ReviewForm {
    id: ElementId,
    number: usize,
    verdict: ReviewMark,
    summary: AnyElement,
    room: Size<Pixels>,
    own: bool,
    needs_words: bool,
    focused: bool,
    sending: bool,
    comments: usize,
    replies: usize,
    unsaved_comments: usize,
    unsaved_replies: usize,
    editing: bool,
    pushed: Option<(SharedString, &'static str)>,
    failed: Option<SharedString>,
    keys: [Option<SharedString>; 2],
    on_verdict: Option<Callback<ReviewMark>>,
    on_show_comments: Option<Callback<()>>,
    on_save: Option<Callback<()>>,
    on_edit: Option<Callback<()>>,
    on_show_commits: Option<Callback<()>>,
    on_cancel: Option<Callback<()>>,
    on_send: Option<Callback<()>>,
}

impl ReviewForm {
    /// How many rows the summary's input should show.
    pub const ROWS: usize = 4;

    /// For pull request `number`, where `summary` takes the text. It's never larger than `room`,
    /// and what doesn't fit over its buttons scrolls.
    pub fn new(
        id: impl Into<ElementId>,
        number: usize,
        verdict: ReviewMark,
        summary: impl IntoElement,
        room: Size<Pixels>,
    ) -> Self {
        Self {
            id: id.into(),
            number,
            verdict,
            summary: summary.into_any_element(),
            room,
            own: false,
            needs_words: false,
            focused: false,
            sending: false,
            comments: 0,
            replies: 0,
            unsaved_comments: 0,
            unsaved_replies: 0,
            editing: false,
            pushed: None,
            failed: None,
            keys: [None, None],
            on_verdict: None,
            on_show_comments: None,
            on_save: None,
            on_edit: None,
            on_show_commits: None,
            on_cancel: None,
            on_send: None,
        }
    }

    /// On someone's own pull request where that takes no verdict, only comments.
    pub fn own(mut self, own: bool) -> Self {
        self.own = own;
        if own {
            self.verdict = ReviewMark::Commented;
        }
        self
    }

    /// Whether it can't be sent before the summary says something, or a comment goes with it.
    pub fn needs_words(mut self, needs_words: bool) -> Self {
        self.needs_words = needs_words;
        self
    }

    /// Whether the summary has the keyboard.
    pub fn focused(mut self, focused: bool) -> Self {
        self.focused = focused;
        self
    }

    pub fn sending(mut self, sending: bool) -> Self {
        self.sending = sending;
        self
    }

    /// How many comments go with it, `unsaved` of which couldn't be saved. It can't be sent until
    /// they are, or it would go without them.
    pub fn comments(mut self, count: usize, unsaved: usize) -> Self {
        self.comments = count;
        self.unsaved_comments = unsaved;
        self
    }

    /// How many replies are sent with the review, `unsaved` of which couldn't be saved. The review
    /// can't be sent until they are, or it would go out without them.
    pub fn replies(mut self, count: usize, unsaved: usize) -> Self {
        self.replies = count;
        self.unsaved_replies = unsaved;
        self
    }

    fn unsaved(&self) -> usize {
        self.unsaved_comments + self.unsaved_replies
    }

    /// Whether one of its comments is still being changed. It can't be sent until that's done, or
    /// the old words would go out.
    pub fn editing(mut self, editing: bool) -> Self {
        self.editing = editing;
        self
    }

    /// Warns the person about commits they haven't seen. The first part says who pushed them, such as
    /// "ragna pushed 2 commits", and the second is the label of the button that shows them.
    pub fn pushed(mut self, pushed: Option<(SharedString, &'static str)>) -> Self {
        self.pushed = pushed;
        self
    }

    /// Says why it couldn't be sent.
    pub fn failed(mut self, why: Option<impl Into<SharedString>>) -> Self {
        self.failed = why.map(Into::into);
        self
    }

    /// The keys that cancel and that send it.
    pub fn keys(mut self, cancel: Option<SharedString>, send: Option<SharedString>) -> Self {
        self.keys = [cancel, send];
        self
    }

    pub fn on_verdict(
        mut self,
        handler: impl Fn(ReviewMark, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_verdict = Some(Rc::new(handler));
        self
    }

    pub fn on_show_comments(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_show_comments = Some(callback(handler));
        self
    }

    /// Tries to save the comments that aren't.
    pub fn on_save(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_save = Some(callback(handler));
        self
    }

    /// Goes back to the comment that's being changed.
    pub fn on_edit(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_edit = Some(callback(handler));
        self
    }

    pub fn on_show_commits(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_show_commits = Some(callback(handler));
        self
    }

    pub fn on_cancel(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_cancel = Some(callback(handler));
        self
    }

    pub fn on_send(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_send = Some(callback(handler));
        self
    }

    fn is_ready(&self) -> bool {
        !self.sending && self.unsaved() == 0 && !self.editing && !self.needs_words
    }

    fn verdicts(&self, window: &Window) -> SegmentedControl {
        let id = child_id(&self.id, "verdict");
        let at = CHOICES.iter().position(|it| it.mark == self.verdict);
        let control = if FormPanel::is_roomy(self.room, window) {
            let options = CHOICES.map(|it| (it.mark.icon_name(), it.mark.color(), it.name));
            SegmentedControl::labeled(id, options, at)
        } else {
            SegmentedControl::new(id, CHOICES.map(|it| it.short), at).compact()
        };
        control.fill().locked(self.own || self.sending).when_some(
            self.on_verdict.clone(),
            |control, handler| {
                control.on_select(move |at, window, cx| handler(CHOICES[at].mark, window, cx))
            },
        )
    }

    /// What goes with it, and what the person should know before they send it.
    fn lines(&self) -> Vec<FormLine> {
        let muted: ColorRole = |colors| colors.text_muted;
        let failed: ColorRole = |colors| colors.diff_removed;
        let verb = |count, one, more| if count == 1 { one } else { more };
        let count = self.comments + self.replies;
        let goes = verb(count, "goes", "go");
        let with_it = match counted(self.comments, self.replies) {
            Some(some) => format!("{some} {goes} with it"),
            None if self.needs_words => "Write a summary, or comment on a line first".into(),
            None => "No comments to send with it".into(),
        };
        let comments = FormLine::new(IconName::MessageSquare, muted, with_it);
        let comments = match count {
            0 => comments,
            _ => comments.button("Show", &self.on_show_comments),
        };
        let isnt = verb(self.unsaved(), "isn't", "aren't");
        let unsaved = counted(self.unsaved_comments, self.unsaved_replies);
        let unsaved = unsaved.map(|some| {
            let text = format!("{some} {isnt} saved on GitHub yet");
            FormLine::new(IconName::CircleX, failed, text).button("Try again", &self.on_save)
        });
        let editing = self.editing.then(|| {
            let text = "You're still changing a comment";
            FormLine::new(IconName::Pencil, |colors| colors.diff_modified, text)
                .button("Go to it", &self.on_edit)
        });
        let pushed = self.pushed.as_ref().map(|(pushed, show)| {
            FormLine::unseen_commits(pushed).button(show, &self.on_show_commits)
        });
        let why = self.failed.clone();
        let why = why.map(|why| FormLine::new(IconName::CircleX, failed, why));
        let lines = [Some(comments), unsaved, editing, pushed, why];
        lines.into_iter().flatten().collect()
    }
}

/// Such as "1 comment and 2 replies", or `None` when both counts are 0.
fn counted(comments: usize, replies: usize) -> Option<String> {
    let count = |count: usize, one: &str, more: &str| match count {
        0 => None,
        1 => Some(format!("1 {one}")),
        _ => Some(format!("{count} {more}")),
    };
    let comments = count(comments, "comment", "comments");
    match (comments, count(replies, "reply", "replies")) {
        (Some(comments), Some(replies)) => Some(format!("{comments} and {replies}")),
        (comments, replies) => comments.or(replies),
    }
}

impl RenderOnce for ReviewForm {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let ready = self.is_ready();
        let stuck = self.failed.is_some() || self.unsaved() > 0 || self.editing;
        let verdicts = self.verdicts(window);
        let lines = self.lines();
        let title = match self.own {
            true => format!("Review your own #{}", self.number),
            false => format!("Review #{}", self.number),
        };
        let own = self.own.then(|| {
            div()
                .typeset(cx.density().small)
                .text_color(cx.theme().colors.text_muted)
                .child(
                    "GitHub doesn't let you approve or ask for changes on your own pull request.",
                )
        });
        let summary = text_area(self.summary, self.focused, cx)
            .debug_selector(|| "review-summary".into())
            .flex_none();
        let [cancel_keys, send_keys] = self.keys;
        let cancel = Button::new("cancel-review", "Cancel").disabled(self.sending);
        let cancel = clicks(cancel, self.on_cancel);
        let choice = CHOICES.iter().find(|it| it.mark == self.verdict);
        let label = match (self.sending, &self.failed) {
            (true, _) => "Sending",
            (false, Some(_)) => "Try again",
            (false, None) => choice.map_or("Send", |it| it.sends),
        };
        let send = Button::new("send-review", label)
            .style(ButtonStyle::Primary)
            .busy(self.sending)
            .disabled(!ready && !self.sending);
        let send = clicks(send, self.on_send);
        FormPanel::new(self.id, "review-form", title, self.room)
            .stuck(stuck)
            .child(verdicts)
            .children(own)
            .child(summary)
            .children(lines.into_iter().map(|line| line.draw(cx)))
            .buttons([
                cancel.when_some(cancel_keys, Button::shortcut),
                send.when_some(send_keys, Button::shortcut),
            ])
    }
}

#[cfg(feature = "mocks")]
mod mocks;
#[cfg(feature = "mocks")]
pub(crate) use mocks::mocks;

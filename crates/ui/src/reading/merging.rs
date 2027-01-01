//! The form that merges a pull request with the ones under it, over the page.

use std::rc::Rc;

use components::{DONE_FOR, MergeForm, MessagePart};
use gpui::{
    AnyElement, App, Context, Entity, FocusHandle, Focusable, Task, Window, div, prelude::*,
};
use model::{
    Claim, Merge, MergeMethod, MergeQueue, MergeTaken, Mergeable, PullRequest, PullRequestLists,
    PullRequestState, PullRequestSummary, merging_before,
};

use super::{
    Dismiss, OpenMerge, OtherPart, ReadingView, Submit,
    new_commits::{show_label, who_pushed},
    review::{over_page, room_for_form},
    stands::why_blocked,
};
use crate::{
    age::about, change_after, shortcut::shortcut, text_input::TextInput, view_callback,
    view_callback_with, while_drawn::keep_while_drawn,
};

/// While the message is being written, whose fields take the keys that type.
pub(super) const MERGING: &str = "ReadingMerge";

#[derive(Default)]
pub(super) struct Merging {
    /// What's written in it stays once it's closed.
    form: Option<Form>,
    open: bool,
}

struct Form {
    /// Holds the focus of its fields, and has it while there are none.
    focus: FocusHandle,
    method: MergeMethod,
    /// Empty when there's no way to merge, or it goes through a merge queue, which has its own method
    /// and message.
    messages: Vec<Message>,
    sent: Option<Sent>,
}

/// What the form asked the forge for, until that's refused.
struct Sent {
    /// As it was then, which the form goes on showing while the one on the page changes.
    full: Rc<PullRequest>,
    /// Until the form is drawn.
    claim: Option<Claim>,
    /// Closes the form once it has said for a moment that it's done.
    done: Option<Task<()>>,
}

/// The message for one way to merge. Each has its own, since the forge's differ too.
struct Message {
    /// What the forge would write.
    forges: Merge,
    title: Entity<TextInput>,
    body: Entity<TextInput>,
}

impl Message {
    fn new(forges: &Merge, cx: &mut App) -> Self {
        let title = cx.new(|cx| {
            let mut input = TextInput::new(cx);
            input.set_placeholder("Title", cx);
            input
        });
        let body = cx.new(|cx| {
            let mut input = TextInput::area(MergeForm::ROWS..=MergeForm::ROWS, cx);
            input.set_placeholder("Leave it empty and GitHub writes one", cx);
            input
        });
        let mut message = Self {
            forges: forges.clone(),
            title,
            body,
        };
        message.reset(forges, cx);
        message
    }

    fn reset(&mut self, forges: &Merge, cx: &mut App) {
        self.forges.clone_from(forges);
        self.title
            .update(cx, |title, cx| title.set_text(forges.title.clone(), cx));
        self.body.update(cx, |body, cx| {
            body.set_text_from_top(forges.body.clone(), cx)
        });
    }

    fn is_changed(&self, cx: &App) -> bool {
        self.written(cx) != self.forges
    }

    fn written(&self, cx: &App) -> Merge {
        Merge {
            method: self.forges.method,
            title: self.title.read(cx).text().to_string(),
            body: self.body.read(cx).text().to_string(),
        }
    }

    fn focused(&self, window: &Window, cx: &App) -> Option<MessagePart> {
        let is_focused = |input: &Entity<TextInput>| input.focus_handle(cx).is_focused(window);
        match (is_focused(&self.title), is_focused(&self.body)) {
            (true, _) => Some(MessagePart::Title),
            (_, true) => Some(MessagePart::Body),
            _ => None,
        }
    }
}

impl Form {
    fn message(&self) -> Option<&Message> {
        self.messages
            .iter()
            .find(|it| it.forges.method == self.method)
    }

    fn focus(&self, window: &mut Window, cx: &mut App) {
        let message = self
            .message()
            .filter(|it| it.forges.method != MergeMethod::Rebase);
        let title = message.map(|message| message.title.focus_handle(cx));
        window.focus(title.as_ref().unwrap_or(&self.focus), cx);
    }
}

/// What it goes by, also in little room.
fn names(method: MergeMethod) -> [&'static str; 2] {
    match method {
        MergeMethod::MergeCommit => ["Merge commit", "Merge"],
        MergeMethod::Squash => ["Squash"; 2],
        MergeMethod::Rebase => ["Rebase"; 2],
    }
}

/// `full` and the open ones that merge with it, the last to merge first.
fn those_that_merge(full: &PullRequest) -> Vec<&PullRequestSummary> {
    let under = merging_before(&full.stack, full.pull.number);
    let under = under.filter(|pull| pull.state == PullRequestState::Open);
    let mut merging: Vec<_> = under.chain([&full.pull]).collect();
    merging.reverse();
    merging
}

fn title(full: &PullRequest, count: usize) -> String {
    let base = full.target();
    match count {
        1 => format!("Merge #{} into {base}", full.pull.number),
        _ => format!("Merge {count} pull requests into {base}"),
    }
}

/// Those the person can pick from.
fn ways(full: &PullRequest) -> &[Merge] {
    match full.queue {
        Some(_) => &[],
        None => &full.ways,
    }
}

/// What `queue` does with `count` pull requests.
fn queues(full: &PullRequest, queue: &MergeQueue, count: usize) -> String {
    let go = match count {
        1 => "It goes",
        _ => "They go",
    };
    let through = format!("{go} through {}'s merge queue", full.target());
    match queue.wait {
        Some(wait) => format!("{through}, which takes {}", about(wait)),
        None => through,
    }
}

/// Which commits the base gets when `count` pull requests merge.
fn makes(full: &PullRequest, count: usize, method: MergeMethod) -> String {
    let base = full.target();
    if count > 1 {
        let message = format!(
            "The message is for #{}. The others get GitHub's own.",
            full.pull.number
        );
        return match method {
            MergeMethod::MergeCommit => {
                format!("Each goes on {base} with its own merge commit. {message}")
            }
            MergeMethod::Squash => format!("Each becomes 1 commit on {base}. {message}"),
            MergeMethod::Rebase => format!("Their commits are replayed on {base}"),
        };
    }
    let (commits, go, are) = match full.commits.len() {
        1 => ("Its commit".into(), "goes", "is"),
        // The forge names no more than that.
        0 | 100.. => ("Its commits".into(), "go", "are"),
        count => (format!("Its {count} commits"), "go", "are"),
    };
    match method {
        MergeMethod::MergeCommit => format!("{commits} {go} on {base}, with a merge commit"),
        MergeMethod::Squash if full.commits.len() == 1 => format!("It becomes 1 commit on {base}"),
        MergeMethod::Squash => format!("{commits} become 1 on {base}"),
        MergeMethod::Rebase => format!("{commits} {are} replayed on {base}"),
    }
}

impl ReadingView {
    fn merging_form(&self) -> Option<&Form> {
        let merging = &self.pull_request.as_ref()?.merging;
        merging.form.as_ref().filter(|_| merging.open)
    }

    pub(super) fn is_merge_open(&self) -> bool {
        self.merging_form().is_some()
    }

    /// Whether the person may merge it, now or once nothing is in the way.
    pub(super) fn offers_merge(&self, cx: &App) -> bool {
        let forge = self.pull_request.as_ref().map(|it| it.forge.read(cx));
        let full = forge.and_then(|forge| forge.known().full());
        full.is_some_and(|full| full.mergeable.is_some())
    }

    pub(super) fn open_merge(
        &mut self,
        _: &OpenMerge,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.offers_merge(cx) {
            return cx.propagate();
        }
        if !self.is_merge_open() {
            self.make_way_for_form(window, cx);
        }
        let Some(pull_request) = &mut self.pull_request else {
            return;
        };
        let forge = pull_request.forge.clone();
        let Some(full) = forge.read(cx).known().full().cloned() else {
            return;
        };
        let merging = &mut pull_request.merging;
        let form = merging.form.get_or_insert_with(|| {
            let ways = ways(&full);
            let last = PullRequestLists::last_method(forge.read(cx).repository(), cx);
            let known = last.filter(|last| ways.iter().any(|way| way.method == *last));
            let first = ways.first().map(|way| way.method);
            Form {
                focus: cx.focus_handle(),
                method: known.or(first).unwrap_or(MergeMethod::MergeCommit),
                messages: (ways.iter()).map(|way| Message::new(way, cx)).collect(),
                sent: None,
            }
        });
        form.focus(window, cx);
        if !std::mem::replace(&mut merging.open, true) {
            // Finds newer commits, and whether it can still merge.
            forge.update(cx, |forge, cx| forge.read(cx)).detach();
        }
        cx.notify();
    }

    pub(super) fn close_merge(&mut self, cx: &mut Context<Self>) {
        let Some(pull_request) = &mut self.pull_request else {
            return;
        };
        let merging = &mut pull_request.merging;
        if std::mem::take(&mut merging.open) {
            let is_done = |form: &mut Form| form.sent.as_ref().is_some_and(|it| it.done.is_some());
            let form = merging.form.as_ref();
            self.put_away = form.map(|form| form.focus.clone());
            merging.form.take_if(is_done);
            cx.notify();
        }
    }

    /// Has the form say so for a moment before it closes.
    pub(super) fn merge_taken(&mut self, _: &MergeTaken, cx: &mut Context<Self>) {
        let Some(pull_request) = &mut self.pull_request else {
            return;
        };
        let Merging { form, open } = &mut pull_request.merging;
        let sent = form.as_mut().and_then(|form| form.sent.as_mut());
        if let Some(sent) = sent.filter(|_| *open) {
            let close = |view: &mut Self| {
                if let Some(pull_request) = &mut view.pull_request {
                    let merging = std::mem::take(&mut pull_request.merging);
                    view.put_away = merging.form.map(|form| form.focus);
                }
            };
            sent.done = Some(change_after(DONE_FOR, close, cx));
        }
        cx.notify();
    }

    /// Whether the forge is asked to merge it now.
    fn is_merging(&self, cx: &App) -> bool {
        let forge = self.pull_request.as_ref().map(|it| it.forge.read(cx));
        let changing = forge.and_then(|forge| forge.changing());
        changing.is_some_and(|it| it.asked.merges() && it.failed.is_none())
    }

    /// Closes the form once the pull request can't merge any more, unless the form did that.
    pub(super) fn follow_merging(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = self.merging_form() else {
            return;
        };
        if window.focused(cx).is_none() {
            // The field that had it is gone, such as once a merge queue was turned on.
            form.focus(window, cx);
        }
        if form.sent.is_some() {
            self.claim_merge(window, cx);
        } else if !self.offers_merge(cx) {
            self.close_merge(cx);
        }
    }

    /// The form says how it went for as long as the active window draws it, so a toast doesn't.
    fn claim_merge(&mut self, window: &mut Window, cx: &App) {
        let Some(pull_request) = &mut self.pull_request else {
            return;
        };
        let sent = pull_request.merging.form.as_mut();
        let first = sent.and_then(|form| form.sent.as_mut()?.claim.take());
        if window.is_window_active() {
            let claim = first.unwrap_or_else(|| pull_request.forge.read(cx).claim_merge());
            keep_while_drawn("merge-claim", window, |_| claim);
        }
    }

    /// Has a message that nobody changed say what the forge would write now, such as after someone
    /// else changed the title.
    pub(super) fn show_messages(&mut self, cx: &mut Context<Self>) {
        let under_way = self.is_merging(cx);
        let Some(pull_request) = &mut self.pull_request else {
            return;
        };
        let Some(form) = &mut pull_request.merging.form else {
            return;
        };
        form.sent.take_if(|sent| sent.done.is_none() && !under_way);
        if form.sent.is_some() {
            return;
        }
        let Some(full) = pull_request.forge.read(cx).known().full().cloned() else {
            return;
        };
        let mut messages = Vec::new();
        for way in ways(&full) {
            let mut known = form.messages.iter();
            messages.push(match known.position(|it| it.forges.method == way.method) {
                Some(at) => {
                    let mut known = form.messages.swap_remove(at);
                    if known.forges != *way && !known.is_changed(cx) {
                        known.reset(way, cx);
                    }
                    known
                }
                None => Message::new(way, cx),
            });
        }
        if !messages.iter().any(|it| it.forges.method == form.method)
            && let Some(first) = messages.first()
        {
            form.method = first.forges.method;
        }
        form.messages = messages;
    }

    pub(super) fn other_part(
        &mut self,
        _: &OtherPart,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let message = self.merging_form().and_then(Form::message);
        let other = message.and_then(|message| match message.focused(window, cx)? {
            MessagePart::Title => Some(&message.body),
            MessagePart::Body => Some(&message.title),
        });
        match other.map(|other| other.focus_handle(cx)) {
            Some(other) => window.focus(&other, cx),
            None => cx.propagate(),
        }
    }

    fn pick_method(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let pull_request = self.pull_request.as_mut();
        if let Some(form) = pull_request.and_then(|it| it.merging.form.as_mut())
            && let Some(picked) = form.messages.get(at)
        {
            form.method = picked.forges.method;
            form.focus(window, cx);
            cx.notify();
        }
    }

    /// Does nothing while something is in the way, or once it was asked for.
    pub(super) fn merge(&mut self, cx: &mut Context<Self>) {
        let Some(form) = self.merging_form().filter(|form| form.sent.is_none()) else {
            return;
        };
        let written = form.message().map(|message| message.written(cx));
        let Some((pull_request, seen)) = self.pull_request.as_ref().zip(self.seen_commit()) else {
            return;
        };
        let forge = &pull_request.forge;
        let Some(full) = forge.read(cx).known().full().cloned() else {
            return;
        };
        let blocked = matches!(full.mergeable, None | Some(Mergeable::Blocked(_)));
        if !blocked && self.new_commits(cx).is_none() {
            let plan = full.merge_plan(seen.to_owned());
            forge.update(cx, |forge, cx| match (plan.queue, written) {
                (true, _) => forge.enqueue(plan, cx),
                (false, Some(merge)) => forge.merge(plan, merge, cx),
                (false, None) => {}
            });
            let under_way = self.is_merging(cx);
            if let Some(pull_request) = self.pull_request.as_mut().filter(|_| under_way)
                && let Some(form) = &mut pull_request.merging.form
            {
                form.sent = Some(Sent {
                    full,
                    claim: Some(pull_request.forge.read(cx).claim_merge()),
                    done: None,
                });
            }
        }
    }

    pub(super) fn merge_form(&self, window: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        let form = self.merging_form()?;
        let message = form.message();
        let forge = self.pull_request.as_ref()?.forge.read(cx);
        let sent = form.sent.as_ref();
        let full = sent.map_or(forge.known().full()?, |sent| &sent.full);
        let room = room_for_form(self.bounds.get()?, window);
        let merging = those_that_merge(full);
        let picked = form
            .messages
            .iter()
            .position(|it| it.forges.method == form.method);
        let blocked = match full.mergeable {
            Some(Mergeable::Blocked(block)) => Some(why_blocked(block, full)),
            _ => None,
        };
        let new = self.new_commits(cx);
        let failed = forge.changing().is_some_and(|it| it.asked.merges());
        let failed = self.not_changed(cx).filter(|_| failed);
        let done = sent.filter(|sent| sent.done.is_some());
        let done = done.map(|_| match full.queue {
            Some(_) => "Queued",
            None => "Merged",
        });
        let queue = full.queue.as_ref();
        let queue = queue.map(|queue| queues(full, queue, merging.len()));
        let makes = message.map(|_| makes(full, merging.len(), form.method));
        let message = message.filter(|it| it.forges.method != MergeMethod::Rebase);
        let drawn = MergeForm::new("merge-form", title(full, merging.len()), room)
            .queue(queue)
            .makes(makes)
            .methods(
                form.messages.iter().map(|it| names(it.forges.method)),
                picked.unwrap_or(0),
            )
            .pulls(merging.iter().map(|pull| (pull.number, pull.title.clone())))
            .when_some(message, |drawn, message| {
                let (title, body) = (message.title.clone(), message.body.clone());
                drawn.message(title, body, message.focused(window, cx))
            })
            .unsent(forge.waiting())
            .pushed(new.map(|new| (who_pushed(&new), show_label(&new))))
            .blocked(blocked)
            .failed(failed)
            .merging(self.is_merging(cx))
            .done(done)
            .keys(shortcut(&Dismiss, cx), shortcut(&Submit, cx))
            .on_method(view_callback_with(cx, Self::pick_method))
            .on_show_commits(view_callback(cx, |this: &mut Self, _, cx| {
                this.show_commits(cx)
            }))
            .on_cancel(view_callback(cx, |this: &mut Self, _, cx| {
                this.close_merge(cx)
            }))
            .on_merge(view_callback(cx, |this: &mut Self, _, cx| this.merge(cx)));
        let drawn = div()
            .key_context(MERGING)
            .track_focus(&form.focus)
            .on_action(cx.listener(Self::other_part))
            .child(drawn);
        Some(over_page(drawn, cx))
    }
}

#[cfg(test)]
mod tests;

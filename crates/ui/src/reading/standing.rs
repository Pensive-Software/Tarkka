//! Where a pull request stands, such as a draft, with the button that takes it further, a menu of
//! what else can be done to it, and the question before some of that.

use components::{
    Avatar, Button, DrawnApart as _, Icon, IconName, MenuAction, SplitButton, WarningDialog,
    text_tooltip,
};
use gpui::{AnyElement, App, Context, Div, FontWeight, SharedString, Window, div, prelude::*};
use model::{
    Asked, CheckState, Mergeable, PullRequest, PullRequestState, PullRequestSummary, QueuePlace,
    StateChange, WriteProblem,
};
use theme::{ActiveTheme, ColorRole, Dp, IconSize, Typeset, dp};

use super::{
    OpenMerge, ReadingEvent, ReadingView, Submit,
    checks::{check_icon, failed_mark},
    facts::ROW,
    pull_request::PullRequestPage,
    saving::why_not,
    stands::{above, merged, others, stands},
};
use crate::{
    popover::{self, ClosePopover, Popover, PopoverHost},
    pull_request_icon::pull_request_icon,
    shortcut::shortcut,
    view_callback, view_callback_with,
};

/// Between the icon and the word after it.
const GAP: Dp = dp(9.);

/// The menu behind the arrow of the button.
#[derive(PartialEq)]
pub(super) struct More;

/// The dialog that asks whether to change it like this.
pub(super) struct Confirm(pub StateChange);

impl PopoverHost<More> for ReadingView {
    fn popover(&mut self) -> &mut Popover<More> {
        &mut self.more
    }
}

impl PopoverHost<Confirm> for ReadingView {
    fn popover(&mut self) -> &mut Popover<Confirm> {
        &mut self.confirm
    }
}

struct Words {
    does: &'static str,
    doing: &'static str,
    done: &'static str,
}

fn words(change: StateChange) -> Words {
    let (does, doing, done) = match change {
        StateChange::MarkReady => ("Mark as ready", "Marking as ready", "marked as ready"),
        StateChange::ConvertToDraft => (
            "Convert to draft",
            "Converting to draft",
            "converted to a draft",
        ),
        StateChange::Close => ("Close", "Closing", "closed"),
        StateChange::Reopen => ("Reopen", "Reopening", "reopened"),
        StateChange::LeaveQueue => (
            "Leave the queue",
            "Leaving the queue",
            "taken out of the merge queue",
        ),
    };
    Words { does, doing, done }
}

/// What the change makes of a pull request, as [`pull_request_icon`] draws it.
fn icon(change: StateChange) -> (IconName, ColorRole) {
    match change {
        StateChange::MarkReady | StateChange::Reopen => {
            (IconName::GitPullRequest, |colors| colors.diff_added)
        }
        StateChange::ConvertToDraft => (IconName::GitPullRequestDraft, |colors| colors.text_muted),
        StateChange::Close => (IconName::GitPullRequestClosed, |colors| colors.diff_removed),
        StateChange::LeaveQueue => (IconName::Clock, |colors| colors.diff_modified),
    }
}

/// "Merging" and "merged", or the same for a change.
fn doing_and_done(asked: Asked) -> (&'static str, &'static str) {
    match asked {
        Asked::Merge(_) => ("Merging", "merged"),
        Asked::Enqueue => ("Merging", "added to the merge queue"),
        Asked::Change(change) => {
            let Words { doing, done, .. } = words(change);
            (doing, done)
        }
    }
}

/// The open pull request that merges next, once `full` has.
fn next_in_stack(full: &PullRequest) -> Option<&PullRequestSummary> {
    if full.pull.state != PullRequestState::Merged {
        return None;
    }
    let mut stack = full.stack.iter();
    stack.find(|it| it.number == full.pull.number)?;
    stack.find(|it| it.state == PullRequestState::Open)
}

impl ReadingView {
    pub(super) fn standing_beside(&self, full: &PullRequest, cx: &Context<Self>) -> Div {
        div()
            .child(self.state(full, |words| words.flex_col().gap_0p5(), cx))
            .children(self.next_button(full, cx).map(|button| {
                let row = div().flex().mt(dp(12.));
                row.child(button)
            }))
            .children(self.why_not_changed(cx))
    }

    pub(super) fn standing_under_title(&self, full: &PullRequest, cx: &Context<Self>) -> Div {
        // What the word leaves out goes under it when there's no room beside it.
        let state = self.state(
            full,
            |words| words.flex_wrap().items_center().gap_x(dp(12.)),
            cx,
        );
        let row = div()
            .flex()
            .items_center()
            .gap(dp(12.))
            .min_h(ROW)
            .child(state.flex_1())
            .children(self.next_button(full, cx));
        div().child(row).children(self.why_not_changed(cx))
    }

    /// `lay_out` places the word and what it leaves out.
    fn state(&self, full: &PullRequest, lay_out: impl FnOnce(Div) -> Div, cx: &App) -> Div {
        let colors = &cx.theme().colors;
        let now = self.projects.read(cx).now();
        let (state, note) = stands(full, now);
        let merged = merged(full, now).map(|(by, when)| {
            let name = if *by == full.me { "you" } else { by };
            div()
                .id("merged-by")
                .debug_selector(|| format!("merged-by:{by}"))
                .flex()
                .items_center()
                .gap(dp(6.))
                .typeset(cx.density().small)
                .text_color(colors.text_faint)
                .with_tooltip(text_tooltip(format!("Merged by {name}").into()))
                .child(Avatar::new(by.clone()).small())
                .child(when)
        });
        let sized = |icon: Icon| icon.size(IconSize::Medium).into_any_element();
        let mark = match (full.queued(), full.mergeable) {
            (Some(QueuePlace { checking: true, .. }), _) => {
                check_icon("queue-checks", CheckState::Running, cx)
            }
            (Some(_), _) => sized(Icon::new(IconName::Clock).color(colors.diff_modified)),
            (None, Some(Mergeable::Ready)) => {
                sized(Icon::new(IconName::GitMerge).color(colors.diff_added))
            }
            (None, Some(Mergeable::Blocked(_))) => sized(failed_mark(cx)),
            (None, Some(Mergeable::Unknown) | None) => sized(pull_request_icon(&full.pull, colors)),
        };
        let icon = div()
            .flex()
            .flex_none()
            .items_center()
            .h(cx.density().body.line_height)
            .child(mark);
        let word = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(GAP)
            .max_w_full()
            .child(
                div()
                    .debug_selector(|| "stands-word".into())
                    .max_w_full()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colors.text_strong)
                    .child(state),
            )
            .children(merged);
        let note = note.map(|note| {
            div()
                .debug_selector(|| "stands-note".into())
                .max_w_full()
                .typeset(cx.density().small)
                .text_color(colors.text_faint)
                .child(note)
        });
        let words = lay_out(div().flex().flex_1().min_w_0());
        div()
            .debug_selector(|| format!("stands:{state}"))
            .flex()
            .min_w_0()
            .gap(GAP)
            .child(icon)
            .child(words.child(word).children(note))
    }

    /// `None` when there's nothing the person may do to it, or it's in the merge queue and they may not
    /// take it out.
    fn next_button(&self, full: &PullRequest, cx: &Context<Self>) -> Option<AnyElement> {
        if full.queued().is_some() && !full.can.contains(&StateChange::LeaveQueue) {
            return None;
        }
        let changing = self.pull_request.as_ref()?.forge.read(cx).changing();
        let changing = changing.filter(|it| it.failed.is_none());
        let (button, more) = if self.offers_merge(cx) {
            let button = Button::new("merge", "Merge")
                .disabled(matches!(full.mergeable, Some(Mergeable::Blocked(_))))
                .tooltip("Merge", shortcut(&OpenMerge, cx))
                // Open, it takes no click: that's outside the form, which closes it.
                .when(!self.is_merge_open(), |button| {
                    button.on_click(view_callback(cx, |this: &mut Self, window, cx| {
                        this.open_merge(&OpenMerge, window, cx)
                    }))
                });
            (button, &*full.can)
        } else if let Some((&change, more)) = full.can.split_first() {
            let does = words(change).does;
            let button = Button::new(does, does)
                .on_click(view_callback(cx, move |this: &mut Self, window, cx| {
                    this.change_state(change, window, cx)
                }));
            (button, more)
        } else {
            let above = next_in_stack(full)?.clone();
            let button = Button::new(("open", above.number), format!("Open #{}", above.number))
                .on_click(view_callback(cx, move |_: &mut Self, _, cx| {
                    cx.emit(ReadingEvent::OpenStacked(above.clone().into()))
                }));
            (button, &[][..])
        };
        let button = match changing {
            Some(changing) => Button::new("next", doing_and_done(changing.asked).0).busy(true),
            None => button,
        };
        let more = more.to_vec();
        let actions = more.iter().map(|&change| {
            let (icon, color) = icon(change);
            MenuAction::new(icon, words(change).does).icon_color(color)
        });
        let button = SplitButton::new(button, actions)
            .opened(self.more.opened(&More))
            .on_open(view_callback(cx, |this: &mut Self, window, cx| {
                this.open_popover(More, window, cx)
            }))
            .on_pick(view_callback_with(
                cx,
                move |this: &mut Self, at: usize, window, cx| {
                    this.change_state(more[at], window, cx)
                },
            ))
            .on_close(popover::dismiss::<More, _>(cx));
        let button = div()
            .on_action(popover::close_on_escape::<More, _>(cx))
            .child(button);
        Some(button.into_any_element())
    }

    /// Asks first before it closes, or takes others out of the queue with it.
    fn change_state(&mut self, change: StateChange, window: &mut Window, cx: &mut Context<Self>) {
        let full = self.pull_request.as_ref();
        let full = full.and_then(|it| it.overview.known.full());
        let asks = match change {
            StateChange::Close => true,
            StateChange::LeaveQueue => full.and_then(|full| others(full)).is_some(),
            _ => false,
        };
        match asks {
            true => self.open_popover(Confirm(change), window, cx),
            false => self.change_state_now(change, cx),
        }
    }

    pub(super) fn change_state_now(&self, change: StateChange, cx: &mut Context<Self>) {
        if let Some(pull_request) = &self.pull_request {
            (pull_request.forge).update(cx, |forge, cx| forge.change_state(change, cx));
        }
    }

    /// The change it asks about.
    pub(super) fn asks_to(&self) -> Option<StateChange> {
        self.confirm.key().map(|Confirm(change)| *change)
    }

    /// Stops asking once that can't be done any more, such as when it merged or was closed elsewhere.
    pub(super) fn follow_confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pull_request = self.pull_request.as_ref();
        let full = pull_request.and_then(|it| it.overview.known.full());
        let may = |change| full.is_some_and(|full| full.can.contains(&change));
        if self.asks_to().is_some_and(|change| !may(change)) {
            PopoverHost::<Confirm>::close_popover(self, window, cx);
        }
    }

    pub(super) fn go_ahead(
        &mut self,
        change: StateChange,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        PopoverHost::<Confirm>::close_popover(self, window, cx);
        self.change_state_now(change, cx);
    }

    /// Why the forge didn't take the last change.
    pub(super) fn not_changed(&self, cx: &App) -> Option<SharedString> {
        let forge = self.pull_request.as_ref()?.forge.read(cx);
        let changing = forge.changing()?;
        let error = changing.failed.as_ref()?;
        let may_be_done = error.downcast_ref() == Some(&WriteProblem::Unanswered);
        let (_, done) = doing_and_done(changing.asked);
        Some(why_not(error, done, may_be_done, forge.repository()))
    }

    fn why_not_changed(&self, cx: &App) -> Option<Div> {
        let why = self.not_changed(cx)?;
        let changing = self.pull_request.as_ref()?.forge.read(cx).changing()?;
        if self.is_merge_open() && matches!(changing.asked, Asked::Merge(_) | Asked::Enqueue) {
            // The form says it.
            return None;
        }
        let icon = div().flex().flex_none().items_center();
        let line = div()
            .debug_selector(|| "not-changed".into())
            .flex()
            .gap(GAP)
            .mt(dp(10.))
            .typeset(cx.density().small)
            .text_color(cx.theme().colors.text_muted)
            .child(
                icon.h(cx.density().small.line_height)
                    .child(failed_mark(cx)),
            )
            .child(div().flex_1().min_w_0().child(why));
        Some(line)
    }

    pub(super) fn confirm_dialog(&self, window: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        let (&Confirm(change), opened) = self.confirm.shown()?;
        let PullRequestPage {
            overview, forge, ..
        } = self.pull_request.as_ref()?;
        let full = overview.known.full()?;
        let number = full.pull.number;
        let (title, text, confirm) = match change {
            StateChange::LeaveQueue => (
                format!("Take #{number} out of the merge queue?"),
                // The forge doesn't say which of them are.
                others(full).map(|others| format!("{others} will leave with it if also queued.")),
                "Take it out",
            ),
            _ => {
                let above = above(full);
                let above =
                    above.map(|above| format!("{above} can't merge until it's open again."));
                let unsent = match forge.read(cx).waiting() {
                    0 => None,
                    1 => Some("1 comment you haven't sent stays unsent.".to_owned()),
                    count => Some(format!("{count} comments you haven't sent stay unsent.")),
                };
                let text: Vec<_> = above.into_iter().chain(unsent).collect();
                (
                    format!("Close #{number}?"),
                    Some(text.join(" ")),
                    "Close it",
                )
            }
        };
        let text = text.unwrap_or_default();
        let dialog = WarningDialog::new("change-pull-request", title, "", text, confirm)
            .cancel_keys(shortcut(&ClosePopover, cx))
            .confirm_keys(shortcut(&Submit, cx))
            .on_cancel(popover::dismiss::<Confirm, _>(cx))
            .on_confirm(view_callback(cx, move |this: &mut Self, window, cx| {
                this.go_ahead(change, window, cx)
            }));
        let everywhere = settings::Scope::Everywhere;
        Some(popover::modal::<Confirm, _>(
            dialog, opened, everywhere, window, cx,
        ))
    }
}

#[cfg(test)]
mod tests;

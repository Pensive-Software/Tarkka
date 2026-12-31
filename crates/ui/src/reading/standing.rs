//! Where a pull request stands, such as a draft, with the button that takes it further, a menu of
//! what else can be done to it, and the question before closing it.

use components::{Button, Icon, IconName, MenuAction, SplitButton, WarningDialog};
use gpui::{AnyElement, App, Context, Div, FontWeight, SharedString, Window, div, prelude::*};
use model::{
    Asked, Mergeable, PullRequest, PullRequestState, PullRequestSummary, StateChange, WriteProblem,
};
use theme::{ActiveTheme, Dp, IconSize, Typeset, dp};

use super::{
    OpenMerge, ReadingEvent, ReadingView, Submit,
    checks::failed_mark,
    facts::ROW,
    pull_request::PullRequestPage,
    saving::why_not,
    stands::{above, stands},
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

/// The dialog that asks whether to close the pull request.
pub(super) struct Closing;

impl PopoverHost<More> for ReadingView {
    fn popover(&mut self) -> &mut Popover<More> {
        &mut self.more
    }
}

impl PopoverHost<Closing> for ReadingView {
    fn popover(&mut self) -> &mut Popover<Closing> {
        &mut self.closing
    }
}

struct Words {
    icon: IconName,
    does: &'static str,
    doing: &'static str,
    done: &'static str,
}

fn words(change: StateChange) -> Words {
    let (icon, does, doing, done) = match change {
        StateChange::MarkReady => (
            IconName::GitPullRequest,
            "Mark as ready",
            "Marking as ready",
            "marked as ready",
        ),
        StateChange::ConvertToDraft => (
            IconName::GitPullRequestDraft,
            "Convert to draft",
            "Converting to draft",
            "converted to a draft",
        ),
        StateChange::Close => (IconName::GitPullRequestClosed, "Close", "Closing", "closed"),
        StateChange::Reopen => (IconName::GitPullRequest, "Reopen", "Reopening", "reopened"),
    };
    Words {
        icon,
        does,
        doing,
        done,
    }
}

/// "Merging" and "merged", or the same for a change.
fn doing_and_done(asked: Asked) -> (&'static str, &'static str) {
    match asked {
        Asked::Merge(_) => ("Merging", "merged"),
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
        let (state, note) = stands(full, self.projects.read(cx).now());
        let mark = match full.mergeable {
            Some(Mergeable::Ready) => Icon::new(IconName::GitMerge).color(colors.diff_added),
            Some(Mergeable::Blocked(_)) => failed_mark(cx),
            Some(Mergeable::Unknown) | None => pull_request_icon(&full.pull, colors),
        };
        let icon = div()
            .flex()
            .flex_none()
            .items_center()
            .h(cx.density().body.line_height)
            .child(mark.size(IconSize::Medium));
        let word = div()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(colors.text_strong)
            .child(state);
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

    /// `None` when there's nothing the person may do to it.
    fn next_button(&self, full: &PullRequest, cx: &Context<Self>) -> Option<AnyElement> {
        let changing = self.pull_request.as_ref()?.forge.read(cx).changing();
        let changing = changing.filter(|it| it.failed.is_none());
        let (button, more) = if self.offers_merge(cx) {
            let button = Button::new("next", "Merge")
                .disabled(matches!(full.mergeable, Some(Mergeable::Blocked(_))))
                .tooltip("Merge", shortcut(&OpenMerge, cx))
                .on_click(view_callback(
                    cx,
                    |this: &mut Self, window, cx| match this.is_merge_open() {
                        true => this.close_merge(cx),
                        false => this.open_merge(&OpenMerge, window, cx),
                    },
                ));
            (button, &*full.can)
        } else if let Some((&change, more)) = full.can.split_first() {
            let button = Button::new("next", words(change).does)
                .on_click(view_callback(cx, move |this: &mut Self, window, cx| {
                    this.change_state(change, window, cx)
                }));
            (button, more)
        } else {
            let above = next_in_stack(full)?.clone();
            let button = Button::new("next", format!("Open #{}", above.number)).on_click(
                view_callback(cx, move |_: &mut Self, _, cx| {
                    cx.emit(ReadingEvent::OpenStacked(above.clone().into()))
                }),
            );
            (button, &[][..])
        };
        let button = match changing {
            Some(changing) => Button::new("next", doing_and_done(changing.asked).0).busy(true),
            None => button,
        };
        let more = more.to_vec();
        let actions = more.iter().map(|&change| {
            let Words { icon, does, .. } = words(change);
            MenuAction::new(icon, does)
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

    /// Asks first before it closes.
    fn change_state(&mut self, change: StateChange, window: &mut Window, cx: &mut Context<Self>) {
        match change {
            StateChange::Close => self.open_popover(Closing, window, cx),
            _ => self.change_state_now(change, cx),
        }
    }

    pub(super) fn change_state_now(&self, change: StateChange, cx: &mut Context<Self>) {
        if let Some(pull_request) = &self.pull_request {
            (pull_request.forge).update(cx, |forge, cx| forge.change_state(change, cx));
        }
    }

    pub(super) fn asks_to_close(&self) -> bool {
        self.closing.key().is_some()
    }

    /// Stops asking once it merged or was closed elsewhere.
    pub(super) fn follow_closing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pull_request = self.pull_request.as_ref();
        let full = pull_request.and_then(|it| it.overview.known.full());
        let may_close = full.is_some_and(|full| full.can.contains(&StateChange::Close));
        if self.asks_to_close() && !may_close {
            PopoverHost::<Closing>::close_popover(self, window, cx);
        }
    }

    pub(super) fn close_it(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        PopoverHost::<Closing>::close_popover(self, window, cx);
        self.change_state_now(StateChange::Close, cx);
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
        if self.is_merge_open() && matches!(changing.asked, Asked::Merge(_)) {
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

    pub(super) fn closing_dialog(&self, window: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        let (_, opened) = self.closing.shown()?;
        let PullRequestPage {
            overview, forge, ..
        } = self.pull_request.as_ref()?;
        let full = overview.known.full()?;
        let above = above(full).map(|above| format!("{above} can't merge until it's open again."));
        let unsent = match forge.read(cx).waiting() {
            0 => None,
            1 => Some("1 comment you haven't sent stays unsent.".to_owned()),
            count => Some(format!("{count} comments you haven't sent stay unsent.")),
        };
        let text = above
            .into_iter()
            .chain(unsent)
            .collect::<Vec<_>>()
            .join(" ");
        let title = format!("Close #{}?", full.pull.number);
        let dialog = WarningDialog::new("close-pull-request", title, "", text, "Close it")
            .cancel_keys(shortcut(&ClosePopover, cx))
            .confirm_keys(shortcut(&Submit, cx))
            .on_cancel(popover::dismiss::<Closing, _>(cx))
            .on_confirm(view_callback(cx, Self::close_it));
        let everywhere = settings::Scope::Everywhere;
        Some(popover::modal::<Closing, _>(
            dialog, opened, everywhere, window, cx,
        ))
    }
}

#[cfg(test)]
mod tests;

//! Where a pull request stands, such as a draft, with the button that takes it further, a menu of
//! what else can be done to it, and the question before closing it.

use components::{Button, FadeText, IconName, MenuAction, SplitButton, WarningDialog};
use gpui::{AnyElement, App, Context, Div, FontWeight, SharedString, Window, div, prelude::*};
use model::{PullRequest, PullRequestState, PullRequestSummary, StateChange, WriteProblem};
use theme::{ActiveTheme, Dp, IconSize, Typeset, dp};

use super::{
    ReadingView, Submit, checks::failed_mark, facts::ROW, pull_request::PullRequestPage,
    saving::why_not,
};
use crate::{
    popover::{self, ClosePopover, Popover, PopoverHost},
    pull_request_icon::pull_request_icon,
    shortcut::shortcut,
    view_callback, view_callback_with,
};

/// Between the icon and the word after it.
const GAP: Dp = dp(9.);
/// More pull requests than this are counted instead of named.
const MOST_NAMED: usize = 3;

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

/// Where it stands, and what that means when the word doesn't say.
fn stands(pull: &PullRequestSummary) -> (&'static str, Option<&'static str>) {
    match pull.state {
        PullRequestState::Open if pull.draft => ("Draft", Some("Not up for review yet")),
        PullRequestState::Open => ("Open", None),
        PullRequestState::Merged => ("Merged", None),
        PullRequestState::Closed => ("Closed", Some("Not merged")),
    }
}

/// The open ones that can't merge before it does, such as "#421 and #424".
fn above(full: &PullRequest) -> Option<String> {
    let mut stack = full.stack.iter();
    stack.find(|it| it.number == full.pull.number)?;
    let above = stack.filter(|it| it.state == PullRequestState::Open);
    let above: Vec<_> = above.map(|it| format!("#{}", it.number)).collect();
    Some(match above.as_slice() {
        [] => return None,
        [one] => one.clone(),
        [first @ .., last] if above.len() <= MOST_NAMED => {
            format!("{} and {last}", first.join(", "))
        }
        _ => format!("The {} above it in its stack", above.len()),
    })
}

impl ReadingView {
    pub(super) fn standing_beside(&self, full: &PullRequest, cx: &Context<Self>) -> Div {
        let (state, note) = self.state(full, cx);
        let past_icon = cx.density().icon(IconSize::Medium) + GAP;
        div()
            .child(state)
            .children(note.map(|note| note.mt_0p5().ml(past_icon)))
            .children(self.next_button(full, cx).map(|button| {
                let row = div().flex().mt(dp(12.));
                row.child(button)
            }))
            .children(self.why_not_changed(cx))
    }

    pub(super) fn standing_under_title(&self, full: &PullRequest, cx: &Context<Self>) -> Div {
        let (state, note) = self.state(full, cx);
        let row = div()
            .flex()
            .items_center()
            .gap(dp(12.))
            .min_h(ROW)
            .child(state)
            .child(div().flex_1().min_w_0().children(note))
            .children(self.next_button(full, cx));
        div().child(row).children(self.why_not_changed(cx))
    }

    fn state(&self, full: &PullRequest, cx: &App) -> (Div, Option<Div>) {
        let colors = &cx.theme().colors;
        let (state, note) = stands(&full.pull);
        let icon = pull_request_icon(&full.pull, colors).size(IconSize::Medium);
        let state = div()
            .debug_selector(|| format!("stands:{state}"))
            .flex()
            .flex_none()
            .items_center()
            .gap(GAP)
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(colors.text_strong)
            .child(icon)
            .child(state);
        let note = note.map(|note| {
            div()
                .typeset(cx.density().small)
                .text_color(colors.text_faint)
                .child(FadeText::new(note, |colors| colors.surface_app))
        });
        (state, note)
    }

    /// `None` when there's nothing the person may do to it.
    fn next_button(&self, full: &PullRequest, cx: &Context<Self>) -> Option<AnyElement> {
        let (&next, more) = full.can.split_first()?;
        let changing = self.pull_request.as_ref()?.forge.read(cx).changing();
        let changing = changing.filter(|it| it.failed.is_none());
        let button = match changing {
            Some(changing) => Button::new("next", words(changing.change).doing).busy(true),
            None => Button::new("next", words(next).does)
                .on_click(view_callback(cx, move |this: &mut Self, window, cx| {
                    this.change_state(next, window, cx)
                })),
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
        let done = words(changing.change).done;
        Some(why_not(error, done, may_be_done, forge.repository()))
    }

    fn why_not_changed(&self, cx: &App) -> Option<Div> {
        let why = self.not_changed(cx)?;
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

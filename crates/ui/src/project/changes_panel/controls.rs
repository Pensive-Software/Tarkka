//! The Git work behind the panel's controls: whether it's running, starting it, and the notice on
//! the control that says how it went.

use std::path::Path;

use components::Button;
use gpui::{
    Anchor, AnyElement, App, Context, Entity, SharedString, Task, Window, anchored, deferred, div,
    prelude::*,
};
use model::{Claim, Finished, GitWork, Notice, Projects, Severity};

use super::{ChangesEvent, ChangesPanel, StashVerb};
use crate::{
    project::{Control, show_notice, shown_worktree::ShownWorktree},
    while_drawn::keep_while_drawn,
};

impl ChangesPanel {
    pub(crate) fn sync(&mut self, control: Control, cx: &mut Context<Self>) {
        let sync = match control {
            Control::Fetch => Projects::fetch,
            Control::Pull => Projects::pull,
            Control::Push => Projects::push,
            _ => return,
        };
        self.run_git(control, sync, |_, _, _| {}, cx);
    }

    /// Does nothing while the work is already running, and asks for trust first when the repository
    /// needs it. `done` runs only if this panel is still here once Git finishes. Whatever picks the
    /// work by what's in the worktree asks for trust itself, since that may change while the window
    /// asks.
    pub(super) fn run_git<T: 'static>(
        &mut self,
        control: Control,
        start: impl FnOnce(&mut Projects, &Path, &mut Context<Projects>) -> Task<anyhow::Result<T>>
        + 'static,
        done: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        if self.worktree.is_running(control, cx) {
            return;
        }
        if !self.worktree.trusted(cx) {
            let again = move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
                this.run_git(control, start, done, cx)
            };
            return self.worktree.ask_trust_to(cx, again);
        }
        self.notice.update(cx, |notice, _| notice.clear(control));
        let worktree = self.worktree.path.clone();
        let run = self
            .worktree
            .projects
            .update(cx, |projects, cx| start(projects, &worktree, cx));
        cx.spawn(async move |this, cx| {
            if let Ok(value) = run.await {
                this.update(cx, |this, cx| done(this, value, cx)).ok();
            }
        })
        .detach();
    }

    /// Shows the outcome here whichever window started the work, and the conflict screen when it
    /// stopped on conflicts.
    pub(super) fn finished(
        &mut self,
        _: Entity<Projects>,
        finished: &Finished,
        cx: &mut Context<Self>,
    ) {
        let control = self.worktree.finished(finished);
        if finished.conflicted && finished.operation.worktree() == Some(&self.worktree.path) {
            match control {
                // It can conflict during a merge whose message is already typed.
                Some(Control::Stashed(_)) => cx.emit(ChangesEvent::ResolvePicked(None)),
                _ => self.stopped(cx),
            }
        }
        if let Some(Control::Commit | Control::Abort) = control {
            self.follow_merge(cx);
        }
        if let (Some(control), Some(notice)) = (control, &finished.notice) {
            self.show_notice(control, notice.clone(), cx);
            if matches!(control, Control::Stashed(_)) {
                self.keep_last_stash(cx);
            }
        }
    }

    pub(super) fn show_notice(&self, control: Control, notice: Notice, cx: &mut App) {
        show_notice(&self.notice, control, notice, cx);
    }

    pub(super) fn notice_on<'a>(&self, control: Control, cx: &'a App) -> Option<&'a Notice> {
        self.notice.read(cx).on(control)
    }

    /// Whether a control shows: while it's `offered`, and for as long as its outcome does, though
    /// what it acted on is gone by then.
    pub(super) fn is_shown(&self, control: Control, offered: bool, cx: &App) -> bool {
        offered || self.notice_on(control, cx).is_some()
    }

    pub(super) fn result_button(
        &self,
        id: &'static str,
        control: Control,
        rest: impl Into<SharedString>,
        cx: &App,
    ) -> Button {
        let tone = self.notice.read(cx).tone(control);
        Button::new(id, self.result_label(control, rest, cx)).outcome(tone)
    }

    /// Says `rest`, unless how its last use went shows on it.
    pub(super) fn result_label(
        &self,
        control: Control,
        rest: impl Into<SharedString>,
        cx: &App,
    ) -> SharedString {
        let notices = self.notice.read(cx);
        let notice = notices.on(control);
        let severity = notice.map(|notice| notice.severity);
        let newest = || notices.newest(Control::in_header).map(|(it, _)| it) == Some(control);
        // In the notice's own words, since a control can start more than one kind of work. Of the
        // long ones, only the newest or the one whose tooltip shows says so, so two fit side by side.
        let says = match severity {
            Some(Severity::Success) => true,
            Some(Severity::Neutral) => newest(),
            Some(Severity::Error) => control.work().is_some() && notices.says_why(control),
            _ => false,
        };
        match notice.filter(|_| says) {
            Some(notice) => notice.title.clone(),
            None => rest.into(),
        }
    }

    /// The header's controls share [`Self::header_tooltip`].
    pub(super) fn with_notice(
        &self,
        control: Control,
        element: impl IntoElement,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let notice = self
            .notice
            .read(cx)
            .tooltip(control, cx)
            .filter(|_| !control.in_header());
        div()
            .id(SharedString::from(format!("notice-{control:?}")))
            .debug_selector(|| format!("{control:?}"))
            .relative()
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                this.notice.update(cx, |notice, cx| {
                    notice.hover(control, *hovered);
                    cx.notify();
                });
            }))
            .child(Claiming {
                control,
                worktree: self.worktree.clone(),
                child: element.into_any_element(),
            })
            .children(notice.map(|tooltip| {
                div()
                    .absolute()
                    .map(|anchor| match control {
                        Control::Commit => anchor.right_0().bottom_full().mb_1(),
                        Control::StageAll => anchor.left_0().top_full().mt_1(),
                        _ => anchor.right_0().top_full().mt_1(),
                    })
                    .child(deferred(tooltip).priority(1))
            }))
    }

    /// Sits under the header's right edge, so it stays in the panel however tight the header is.
    pub(super) fn header_tooltip(&self, cx: &App) -> Option<impl IntoElement + use<>> {
        let notices = self.notice.read(cx);
        let says_why = |control: Control| control.in_header() && notices.says_why(control);
        let (control, _) = notices.newest(says_why)?;
        let tooltip = notices.tooltip(control, cx)?;
        Some(
            div().absolute().right_2().top_full().mt_1().child(
                // A tooltip wider than the panel reaches over the rail, but never past the window.
                deferred(
                    anchored()
                        .anchor(Anchor::TopRight)
                        .snap_to_window()
                        .child(tooltip),
                )
                .priority(1),
            ),
        )
    }
}

/// A control that claims the results of the Git work it shows for as long as the active window draws
/// it, so a failure it shows doesn't also toast.
#[derive(IntoElement)]
struct Claiming {
    control: Control,
    worktree: ShownWorktree,
    child: AnyElement,
}

impl RenderOnce for Claiming {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        if window.is_window_active() {
            let projects = self.worktree.projects.read(cx);
            let claims: Vec<Claim> = (self.control.shows().into_iter())
                .flat_map(|work| projects.claim(&self.worktree.path, work))
                .collect();
            keep_while_drawn("claims", window, |_| claims);
        }
        self.child
    }
}

impl Control {
    /// Whether it's in the Changes header, whose tooltip shows under the header's right edge.
    pub(super) fn in_header(self) -> bool {
        matches!(
            self,
            Control::Fetch | Control::Pull | Control::Push | Control::Abort
        )
    }

    /// The first kind of work, for a control that starts several.
    pub(in crate::project) fn work(self) -> Option<GitWork> {
        GitWork::ALL
            .into_iter()
            .find(|&work| Control::starting(work) == self)
    }

    /// The Git work whose results it shows. The Stashed row's button shows any stash's.
    pub(in crate::project) fn shows(self) -> Vec<GitWork> {
        let shows = |work| match (Control::starting(work), self) {
            (Control::Stashed(_), Control::Stashed(_)) => true,
            (starting, control) => starting == control,
        };
        GitWork::ALL
            .into_iter()
            .filter(|&work| shows(work))
            .collect()
    }

    pub(in crate::project) fn starting(work: GitWork) -> Self {
        match work {
            GitWork::Fetch => Control::Fetch,
            GitWork::Pull => Control::Pull,
            GitWork::Push => Control::Push,
            GitWork::Commit => Control::Commit,
            GitWork::Stash => Control::Stash,
            GitWork::PopStash => Control::Stashed(StashVerb::Pop),
            GitWork::ApplyStash => Control::Stashed(StashVerb::Apply),
            GitWork::DropStash => Control::Stashed(StashVerb::Drop),
            GitWork::ContinueRebase | GitWork::EndSettling => Control::Commit,
            GitWork::AbortMerge | GitWork::AbortRebase | GitWork::AbortRevert => Control::Abort,
            GitWork::Revert => Control::Revert,
        }
    }
}

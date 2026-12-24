//! The Git work behind the panel's controls: whether it's running, starting it, and the notice on
//! the control that says how it went.

use std::path::Path;

use components::Button;
use gpui::{
    Anchor, App, Context, Entity, SharedString, Task, Window, anchored, deferred, div, prelude::*,
};
use model::{Finished, GitWork, Notice, Operation, Projects, Severity};

use super::{ChangesPanel, StashVerb};
use crate::project::{Control, show_notice};

impl ChangesPanel {
    /// Fetches, pulls or pushes, as the header's buttons and the palette do.
    pub(crate) fn sync(&mut self, control: Control, cx: &mut Context<Self>) {
        let sync = match control {
            Control::Fetch => Projects::fetch,
            Control::Pull => Projects::pull,
            Control::Push => Projects::push,
            _ => return,
        };
        self.run_git(control, sync, |_, (), _| {}, cx);
    }

    /// Whether Git work `control` starts is running in this worktree, from any window.
    pub(crate) fn is_running(&self, control: Control, cx: &App) -> bool {
        let starts = |work: &GitWork| Control::starting(*work) == control;
        GitWork::ALL.into_iter().filter(starts).any(|work| {
            let operation = Operation::git(&self.worktree.path, work);
            self.worktree.projects.read(cx).running(&operation)
        })
    }

    /// Starts the Git work `start` begins for `control`, unless it's already running, once the
    /// repository is trusted. Projects runs it to the end, and the control shows busy until then.
    /// If this panel is still here once Git did it, `done` runs. How it went shows through
    /// [`Self::finished`]. Whatever picks the work by what's in the worktree asks for trust itself,
    /// since that may change while the window asks.
    pub(super) fn run_git<T: 'static>(
        &mut self,
        control: Control,
        start: impl FnOnce(&mut Projects, &Path, &mut Context<Projects>) -> Task<anyhow::Result<T>>
        + 'static,
        done: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        if self.is_running(control, cx) {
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

    /// Shows how Git work in this worktree went on the control that starts it, whichever window
    /// started it.
    pub(super) fn finished(
        &mut self,
        _: Entity<Projects>,
        finished: &Finished,
        cx: &mut Context<Self>,
    ) {
        let Operation::Git { worktree, work } = &finished.operation else {
            return;
        };
        if *worktree == self.worktree.path {
            self.show_notice(Control::starting(*work), finished.notice.clone(), cx);
        }
    }

    /// Shows `notice` beside `control` for a while.
    pub(super) fn show_notice(&self, control: Control, notice: Notice, cx: &mut App) {
        show_notice(&self.notice, control, notice, cx);
    }

    /// The notice on `control`, if it shows one.
    pub(super) fn notice_on<'a>(&self, control: Control, cx: &'a App) -> Option<&'a Notice> {
        self.notice.read(cx).on(control)
    }

    /// Lets go of the claims the last frame made, for a window that no longer draws this panel.
    pub(crate) fn release_claims(&mut self) {
        self.claims.get_mut().clear();
    }

    /// The button for `control`, saying `rest` unless how its last use went shows on it.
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

    /// What `control` says: `rest`, unless how its last use went shows on it.
    pub(super) fn result_label(
        &self,
        control: Control,
        rest: impl Into<SharedString>,
        cx: &App,
    ) -> SharedString {
        let notices = self.notice.read(cx);
        let notice = notices.on(control);
        let severity = notice.map(|notice| notice.severity);
        // In the notice's own words, since a control can start more than one kind of work. Only
        // the failure whose tooltip shows says so, so two fit side by side.
        let says = match severity {
            Some(Severity::Success) => true,
            Some(Severity::Error) => control.work().is_some() && notices.says_why(control),
            _ => false,
        };
        match notice.filter(|_| says) {
            Some(notice) => notice.title.clone(),
            None => rest.into(),
        }
    }

    /// `control` with its notice in a tooltip, above it at the foot of the panel or under it in a
    /// row, and lined up with the edge of the panel it's nearest. The header's controls share
    /// [`Self::header_tooltip`]. Drawing it claims the results it shows.
    pub(super) fn with_notice(
        &self,
        control: Control,
        element: impl IntoElement,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        if self.claiming.get() {
            let projects = self.worktree.projects.read(cx);
            let claims = control
                .shows()
                .into_iter()
                .map(|work| projects.claim(&self.worktree.path, work));
            self.claims.borrow_mut().extend(claims);
        }
        let notice = self
            .notice
            .read(cx)
            .tooltip(control)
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
            .child(element)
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

    /// The tooltip of the header control that says why, under the header's right edge, so it
    /// stays in the panel however tight the header is.
    pub(super) fn header_tooltip(&self, cx: &App) -> Option<impl IntoElement + use<>> {
        let notices = self.notice.read(cx);
        let says_why = |control: Control| control.in_header() && notices.says_why(control);
        let (control, _) = notices.newest(says_why)?;
        let tooltip = notices.tooltip(control)?;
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

/// Where the Changes panel's controls show and which Git work each one stands for.
impl Control {
    /// Whether it's in the Changes header, whose tooltip shows under the header's right edge.
    pub(super) fn in_header(self) -> bool {
        matches!(
            self,
            Control::Fetch | Control::Pull | Control::Push | Control::Abort
        )
    }

    /// The Git work it's named for, for a control that runs Git: the first it starts.
    pub(in crate::project) fn work(self) -> Option<GitWork> {
        GitWork::ALL
            .into_iter()
            .find(|&work| Control::starting(work) == self)
    }

    /// The Git work whose results it shows. The Stashed row's button shows any stash's.
    pub(super) fn shows(self) -> Vec<GitWork> {
        let shows = |work| match (Control::starting(work), self) {
            (Control::Stashed(_), Control::Stashed(_)) => true,
            (starting, control) => starting == control,
        };
        GitWork::ALL
            .into_iter()
            .filter(|&work| shows(work))
            .collect()
    }

    /// The control that starts `work`.
    pub(super) fn starting(work: GitWork) -> Self {
        match work {
            GitWork::Fetch => Control::Fetch,
            GitWork::Pull => Control::Pull,
            GitWork::Push => Control::Push,
            GitWork::Commit => Control::Commit,
            GitWork::Stash => Control::Stash,
            GitWork::PopStash => Control::Stashed(StashVerb::Pop),
            GitWork::ApplyStash => Control::Stashed(StashVerb::Apply),
            GitWork::DropStash => Control::Stashed(StashVerb::Drop),
            GitWork::ContinueRebase => Control::Commit,
            GitWork::AbortMerge | GitWork::AbortRebase => Control::Abort,
        }
    }
}

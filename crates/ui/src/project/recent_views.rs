//! What the project showed, most recent first, for going back to with Ctrl Tab. A file stays
//! listed after its tab closes to make room for another, as every one does while tabs are off, and
//! leaves once the user closes it.

use gpui::{App, Context, EntityId, Focusable, SharedString, Window};
use model::{FileKey, PullRequestSummary, RunKind, Source};

use super::{Panel, ProjectView};

/// How many are remembered.
pub(super) const MOST: usize = 20;

#[derive(Clone, Debug)]
pub(crate) enum RecentView {
    File(FileKey),
    /// Everything uncommitted, or a commit.
    Page(Source),
    RunLog(RunKind, SharedString),
    /// A tab that can't be opened again once it's closed, such as a terminal's.
    Tab(EntityId),
    /// The list of them.
    PullRequests,
    PullRequest(Box<PullRequestSummary>),
    Conflicts,
}

/// A pull request is the same one whatever has changed on it since.
impl PartialEq for RecentView {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::File(key), Self::File(other)) => key == other,
            (Self::Page(source), Self::Page(other)) => source == other,
            (Self::RunLog(kind, name), Self::RunLog(other_kind, other_name)) => {
                kind == other_kind && name == other_name
            }
            (Self::Tab(id), Self::Tab(other)) => id == other,
            (Self::PullRequest(pull), Self::PullRequest(other)) => pull.number == other.number,
            (Self::PullRequests, Self::PullRequests) | (Self::Conflicts, Self::Conflicts) => true,
            _ => false,
        }
    }
}

pub(super) struct RecentViews {
    /// The one shown last comes first.
    views: Vec<RecentView>,
    /// The panel last shown beside the main view, which Pull requests takes the place of.
    beside: Panel,
}

impl Default for RecentViews {
    fn default() -> Self {
        Self {
            views: Vec::new(),
            beside: Panel::Files,
        }
    }
}

impl RecentViews {
    fn visit(&mut self, view: RecentView) {
        if let Some(first) = self.views.first_mut()
            && *first == view
        {
            *first = view;
            return;
        }
        self.views.retain(|other| *other != view);
        self.views.insert(0, view);
        self.views.truncate(MOST);
    }

    pub fn forget(&mut self, views: &[RecentView]) {
        self.views.retain(|view| !views.contains(view));
    }

    /// Forgets its page, and its files opened on their own.
    pub fn forget_source(&mut self, source: &Source) {
        self.views.retain(|view| match view {
            RecentView::Page(of) => of != source,
            RecentView::File(key) => key.source != *source,
            _ => true,
        });
    }
}

impl ProjectView {
    pub(super) fn note_shown(&mut self, cx: &mut Context<Self>) {
        if let Some(view) = self.shown_view(cx) {
            self.recent.visit(view);
        }
        let panel = self.panel(cx);
        if panel != Panel::PullRequests {
            self.recent.beside = panel;
        }
    }

    /// `None` while nothing is open.
    pub(super) fn shown_view(&self, cx: &App) -> Option<RecentView> {
        if self.conflict_screen().is_some() {
            return Some(RecentView::Conflicts);
        }
        if self.panel(cx) != Panel::PullRequests {
            return self.main_view.read(cx).shown_view(cx);
        }
        let open = self.shown_pull_request(cx);
        Some(match open.and_then(|open| open.read(cx).pull()) {
            Some(pull) => RecentView::PullRequest(Box::new(pull.clone())),
            None => RecentView::PullRequests,
        })
    }

    /// The ones there are still to go back to, and the one shown, if any, first. Tabs that haven't
    /// shown since the worktree opened come last.
    pub(super) fn recent_views(&self, cx: &App) -> Vec<RecentView> {
        let seen = self.recent.views.iter();
        let mut views: Vec<_> = (seen.filter(|view| self.can_show(view, cx)).cloned()).collect();
        for view in self.main_view.read(cx).open_views(cx) {
            if !views.contains(&view) {
                views.push(view);
            }
        }
        views
    }

    /// Whether there's still something to go back to.
    pub(super) fn can_show(&self, view: &RecentView, cx: &App) -> bool {
        match view {
            RecentView::PullRequests | RecentView::PullRequest(_) => self.pull_requests.is_some(),
            RecentView::Conflicts => {
                let changes = self.worktree.changes(cx);
                let in_progress = changes.in_progress.as_ref();
                in_progress.is_some_and(|it| !it.conflicted().is_empty())
            }
            view => self.main_view.read(cx).can_show(view, cx),
        }
    }

    pub(super) fn go_back_to(
        &mut self,
        view: &RecentView,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match view {
            RecentView::PullRequests => {
                self.show_panel(Panel::PullRequests, cx);
                self.close_pull_request(cx);
                window.focus(&self.focus_handle, cx);
            }
            RecentView::PullRequest(pull) => {
                window.focus(&self.focus_handle, cx);
                self.go_to_pull_request((**pull).clone(), window, cx);
            }
            RecentView::Conflicts => {
                let screen = self.resolving.as_ref().map(|it| it.screen().read(cx));
                let path = screen.and_then(|it| it.shown_path().map(Into::into));
                self.resolve_conflicts(path, window, cx);
                if let Some(screen) = self.conflict_screen() {
                    window.focus(&screen.focus_handle(cx), cx);
                }
            }
            view => {
                (self.main_view).update(cx, |main_view, cx| main_view.go_back_to(view, window, cx));
                match self.panel(cx) {
                    Panel::PullRequests => self.show_panel(self.recent.beside, cx),
                    Panel::Files | Panel::Changes => self.leave_conflicts(cx),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;

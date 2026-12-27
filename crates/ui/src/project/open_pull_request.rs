//! The pull request that's open in place of the list, and the way back to it.

use gpui::{App, AppContext as _, Context, Entity, Focusable as _, Subscription, Window};
use model::PullRequest;

use super::{Panel, ProjectView};
use crate::reading::{ReadingEvent, ReadingView};

pub(super) struct OpenPullRequest {
    pub view: Entity<ReadingView>,
    _following: [Subscription; 2],
}

impl ProjectView {
    /// Asks for trust first, since reading its files can download them.
    pub(super) fn open_pull_request(
        &mut self,
        pull: PullRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let again = pull.clone();
        let trusted = self.worktree.trusted_or_ask(cx, |this, window, cx| {
            this.open_pull_request(again, window, cx)
        });
        let Some(shown) = self.pull_requests.as_mut().filter(|_| trusted) else {
            return;
        };
        let list = shown.finder.read(cx).list().clone();
        let Some(repository) = list.read(cx).repository().cloned() else {
            return;
        };
        let (number, asked) = (pull.number, repository.clone());
        let ask = move |cx: &mut App| {
            list.update(cx, |list, cx| list.read_one(asked.clone(), number, cx))
        };
        let (worktree, projects) = (self.worktree.path.clone(), self.worktree.projects.clone());
        let sign_in = shown.sign_in.clone();
        let view = cx.new(|cx| {
            ReadingView::pull_request(pull, ask, repository, worktree, projects, sign_in, cx)
        });
        let limited = cx.observe(&view, |this, _, cx| this.follow_limit(cx));
        let left = cx.subscribe_in(&view, window, |this, _, event, window, cx| {
            if let ReadingEvent::Left = event {
                this.close_pull_request(cx);
                window.focus(&this.focus_handle, cx);
            }
        });
        shown.open = Some(OpenPullRequest {
            view,
            _following: [left, limited],
        });
        self.rail.update(cx, |rail, cx| rail.set_filters(None, cx));
        self.name_way_back(cx);
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    /// Goes back to the list, which is as it was left.
    pub(super) fn close_pull_request(&mut self, cx: &mut Context<Self>) {
        let Some(shown) = &mut self.pull_requests else {
            return;
        };
        if shown.open.take().is_some() {
            let filters = shown.filters.clone().into();
            (self.rail).update(cx, |rail, cx| rail.set_filters(Some(filters), cx));
            self.follow_limit(cx);
            cx.notify();
        }
    }

    /// Another window can rename the filter it was opened from, or delete it.
    pub(super) fn name_way_back(&self, cx: &mut Context<Self>) {
        if let Some(shown) = &self.pull_requests
            && let Some(open) = &shown.open
        {
            let finder = shown.finder.read(cx);
            let (place, _) = finder.title(finder.place());
            open.view.update(cx, |view, cx| view.came_from(place, cx));
        }
    }

    /// `None` while something else shows, though one may still be open.
    pub(super) fn shown_pull_request(&self, cx: &App) -> Option<&Entity<ReadingView>> {
        let shown = self.pull_requests.as_ref();
        let shown = shown.filter(|_| self.panel(cx) == Panel::PullRequests)?;
        Some(&shown.open.as_ref()?.view)
    }

    /// Gives it the keyboard when nothing else has it, as after a click on the rail.
    pub(super) fn focus_pull_request(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.focus_handle.is_focused(window)
            && let Some(view) = self.shown_pull_request(cx)
        {
            window.focus(&view.focus_handle(cx), cx);
        }
    }
}

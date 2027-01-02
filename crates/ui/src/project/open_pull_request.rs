//! The pull request that's open in place of the list, and the way back to it.

use gpui::{App, AppContext as _, Context, Entity, Focusable as _, Subscription, Window};
use model::{PullRequestLists, PullRequestSummary, Source};

use super::{Panel, ProjectView};
use crate::{
    blame::OpenBlamed,
    reading::{ReadingEvent, ReadingView, Stack},
};

pub(super) struct OpenPullRequest {
    pub view: Entity<ReadingView>,
    /// The others in its stack that were read since the list was, each as it was left.
    others: Vec<Entity<ReadingView>>,
    _following: [Subscription; 2],
}

impl OpenPullRequest {
    fn other(&self, number: usize, cx: &App) -> Option<Entity<ReadingView>> {
        let mut others = self.others.iter();
        let other = others.find(|view| view.read(cx).number() == Some(number));
        other.cloned()
    }

    fn all(self) -> Vec<Entity<ReadingView>> {
        let mut all = self.others;
        all.push(self.view);
        all
    }
}

impl ProjectView {
    /// Asks for trust first, since reading its files can download them. From one in the same stack,
    /// it goes back to where this one was left.
    pub(super) fn open_pull_request(
        &mut self,
        pull: PullRequestSummary,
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
        let from = shown.open.as_ref();
        if let Some(view) = from.and_then(|open| open.other(pull.number, cx)) {
            let now = self.worktree.projects.read(cx).now();
            view.update(cx, |view, cx| view.catch_up(now, cx));
            return self.show_pull_request(view, window, cx);
        }
        let list = shown.finder.read(cx).list().read(cx);
        let Some(repository) = list.repository().cloned() else {
            return;
        };
        let listed = list.pulls().and_then(|pulls| pulls.get(pull.number));
        let stack = match (from, list.pulls()) {
            (Some(open), _) => open.view.read(cx).stack().map(Stack::for_another),
            (None, pulls) => pulls.map(|pulls| Stack::listed(pulls, pull.number)),
        };
        // The list has more of it than the stack does.
        let pull = listed.cloned().unwrap_or(pull);
        let lists = PullRequestLists::global(cx);
        let forge = lists.update(cx, |lists, cx| lists.open(repository, pull.clone(), cx));
        let Some(forge) = forge else {
            return;
        };
        let (worktree, projects) = (self.worktree.path.clone(), self.worktree.projects.clone());
        let (sign_in, scope) = (shown.sign_in.clone(), self.worktree.scope());
        let view = cx.new(|cx| {
            let read_in = worktree.clone();
            let view = ReadingView::pull_request(pull, forge, read_in, projects, sign_in, cx);
            let view = view.blames(worktree, scope, cx);
            view.in_stack(stack.unwrap_or_default())
        });
        self.show_pull_request(view, window, cx);
    }

    /// Opens a pull request from outside the list, unless it's the one that's open.
    pub(super) fn go_to_pull_request(
        &mut self,
        pull: PullRequestSummary,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_panel(Panel::PullRequests, cx);
        let shown = self.pull_requests.as_ref();
        let open = shown.and_then(|shown| Some(shown.open.as_ref()?.view.read(cx)));
        if open.is_some_and(|open| open.number() == Some(pull.number)) {
            return;
        }
        // The others in its stack stay as they were left.
        let stack = open.and_then(ReadingView::stack);
        if stack.is_none_or(|stack| stack.place(pull.number).is_none()) {
            self.close_pull_request(cx);
        }
        self.open_pull_request(pull, window, cx);
    }

    /// In place of the list, which has to be made by now, or of another one in its stack.
    pub(super) fn show_pull_request(
        &mut self,
        view: Entity<ReadingView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(shown) = &mut self.pull_requests else {
            return;
        };
        let limited = cx.observe(&view, |this, _, cx| this.follow_limit(cx));
        let left = cx.subscribe_in(&view, window, |this, _, event, window, cx| match event {
            ReadingEvent::Left => {
                this.close_pull_request(cx);
                window.focus(&this.focus_handle, cx);
            }
            ReadingEvent::OpenBlamed(OpenBlamed::PullRequest(pull)) => {
                this.go_to_pull_request((**pull).clone(), window, cx)
            }
            ReadingEvent::OpenBlamed(OpenBlamed::Commit(sha)) => {
                this.show_panel(Panel::Changes, cx);
                (this.main_view).update(cx, |main_view, cx| {
                    main_view.open_page(&Source::Commit(sha.clone()), cx)
                });
            }
            ReadingEvent::OpenDefinition(key, offset) => {
                this.show_panel(Panel::Changes, cx);
                let (key, offset) = (key.clone(), *offset);
                (this.main_view).update(cx, |main_view, cx| {
                    main_view.show_definition(key, offset, window, cx)
                });
            }
            ReadingEvent::OpenStacked(pull) => this.open_pull_request((**pull).clone(), window, cx),
            _ => {}
        });
        let others = shown.open.take().map(OpenPullRequest::all);
        let mut others = others.unwrap_or_default();
        others.retain(|other| *other != view);
        shown.open = Some(OpenPullRequest {
            view,
            others,
            _following: [left, limited],
        });
        self.rail.update(cx, |rail, cx| rail.set_filters(None, cx));
        self.follow_limit(cx);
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

//! Searching the branch's commits: the field over the timeline, and the commits that have every word
//! typed in it, which take the timeline's place.

use std::{ops::Range, sync::Arc};

use components::{IconButton, IconName};
use gpui::{
    AnyElement, App, Context, Entity, Focusable as _, HighlightStyle, SharedString, Subscription,
    Task, Window, div, prelude::*,
};
use model::{Commit, History};
use theme::{ActiveTheme, Typeset};

use super::ChangesPanel;
use crate::{
    grouped::grouped,
    search_field::search_field,
    searched::{found_in, lowered},
    text_editing::TextEditing as _,
    text_input::{Changed, TextInput},
    view_callback,
};

pub(super) struct Search {
    pub input: Entity<TextInput>,
    /// `None` until something is typed and looked for, and the timeline stays.
    found: Option<Arc<Found>>,
    _finding: Task<()>,
    _typed: Subscription,
}

pub(super) struct Found {
    /// Lowered.
    words: Vec<String>,
    pub shas: Vec<SharedString>,
    /// How many commits were looked through.
    of: usize,
}

impl Found {
    fn new(history: &History, words: Vec<String>, merges: bool) -> Self {
        let commits = history.commits().iter();
        let listed = commits.filter(|commit| merges || !commit.merge);
        let mut of = 0;
        let found = listed.inspect(|_| of += 1).filter(|it| has(it, &words));
        Self {
            shas: found.map(|commit| commit.sha.clone()).collect(),
            words,
            of,
        }
    }

    /// The parts of `title` to mark, in order and apart.
    fn marks(&self, title: &str) -> Vec<Range<usize>> {
        let words = self.words.iter();
        let mut found: Vec<_> = words.flat_map(|word| found_in(title, word)).collect();
        found.sort_by_key(|range| range.start);
        let mut marks: Vec<Range<usize>> = Vec::new();
        for range in found {
            match marks.last_mut() {
                Some(last) if range.start <= last.end => last.end = last.end.max(range.end),
                _ => marks.push(range),
            }
        }
        marks
    }
}

fn words(typed: &str) -> Vec<String> {
    typed.split_whitespace().map(lowered).collect()
}

/// Only the start of a SHA counts, since a short word such as `add` is somewhere in many.
fn has(commit: &Commit, words: &[String]) -> bool {
    let description = commit.description.as_deref().unwrap_or_default();
    let texts = [&commit.title, &commit.author, description].map(lowered);
    words.iter().all(|word| {
        texts.iter().any(|text| text.contains(word)) || commit.sha.starts_with(word.as_str())
    })
}

impl ChangesPanel {
    /// Selects what's typed when it's already open.
    pub(crate) fn open_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.worktree.changes(cx).head.is_none() {
            return;
        }
        if self.search.is_none() {
            let input = cx.new(|cx| {
                let mut input = TextInput::new(cx);
                input.set_placeholder("Search commits", cx);
                input
            });
            self.search = Some(Search {
                _typed: cx.subscribe(&input, |this, _, _: &Changed, cx| this.find_commits(cx)),
                input,
                found: None,
                _finding: Task::ready(()),
            });
            self.keep_history(cx);
        }
        if let Some(search) = &self.search {
            window.focus(&search.input.focus_handle(cx), cx);
            (search.input).update(cx, |input, cx| input.select_all(window, cx));
        }
        cx.notify();
    }

    /// Returns whether it was open.
    pub(crate) fn close_search(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(search) = self.search.take() else {
            return false;
        };
        if search.input.focus_handle(cx).is_focused(window) {
            window.focus(&self.focus_handle, cx);
        }
        self.keep_history(cx);
        cx.notify();
        true
    }

    pub(super) fn found(&self) -> Option<&Arc<Found>> {
        self.search.as_ref()?.found.as_ref()
    }

    /// What was found before stays until this is.
    pub(super) fn find_commits(&mut self, cx: &mut Context<Self>) {
        self.keep_history(cx);
        let history = self.history().cloned();
        let merges = self.shows_merges(cx);
        let Some(search) = &mut self.search else {
            return;
        };
        cx.notify();
        let typed = search.input.read(cx).text();
        let words = words(typed);
        if words.is_empty() {
            search.found = None;
            search._finding = Task::ready(());
            return;
        }
        let Some(history) = history else {
            return;
        };
        let finding = cx.background_spawn(async move { Found::new(&history, words, merges) });
        search._finding = cx.spawn(async move |this, cx| {
            let found = finding.await;
            this.update(cx, |this, cx| {
                let Some(search) = &mut this.search else {
                    return;
                };
                let before = search.found.as_ref();
                if before.is_none_or(|before| before.words != found.words) {
                    this.timeline.scroll_to_top();
                }
                search.found = Some(Arc::new(found));
                cx.notify();
            })
            .ok();
        });
    }

    pub(super) fn search_button(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        IconButton::new("search-commits", IconName::Search)
            .tooltip("Search commits")
            .on_click(view_callback(cx, Self::open_search))
    }

    pub(super) fn search_box(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let search = self.search.as_ref()?;
        let typed = !search.input.read(cx).text().trim().is_empty();
        let count = match &search.found {
            Some(found) => Some(format!(
                "{} of {} commits",
                grouped(found.shas.len()),
                grouped(found.of)
            )),
            None => (typed && self.is_reading_history()).then(|| "Reading every commit".into()),
        };
        let field = search_field(&search.input, None, window, cx)
            .pr_0p5()
            .child(
                IconButton::new("close-search", IconName::X)
                    .tooltip("Close search")
                    .on_click(view_callback(cx, |this: &mut Self, window, cx| {
                        this.close_search(window, cx);
                    })),
            );
        let count = count.map(|count| {
            div()
                .px_1()
                .typeset(cx.density().label)
                .text_color(cx.theme().colors.text_faint)
                .child(count)
        });
        let search = div().flex().flex_col().flex_none().gap_2().p_2();
        Some(search.child(field).children(count).into_any_element())
    }

    pub(super) fn title_marks(&self, title: &str, cx: &App) -> Vec<(Range<usize>, HighlightStyle)> {
        let mark = HighlightStyle::color(cx.theme().colors.accent_fg);
        let marks = self.found().map(|found| found.marks(title));
        let marks = marks.unwrap_or_default().into_iter();
        marks.map(|range| (range, mark)).collect()
    }
}

#[cfg(test)]
mod tests;

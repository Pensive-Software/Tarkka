//! One thing someone said about a pull request as a whole, and how it shows.

use std::{mem, time::SystemTime};

use components::{Said, Thread};
use gpui::{App, ElementId, Pixels, SharedString, prelude::*};
use markdown::Document;
use model::{ForgeId, Remark, Verdict};
use theme::ActiveTheme;

use crate::{
    age::age_or_now,
    reading::thread_state::ThreadState,
    review_mark::mark,
    written::{Reader, Written},
};

pub(in crate::reading) struct Entry {
    /// `None` without words.
    pub id: Option<ForgeId>,
    pub author: SharedString,
    pub at: SystemTime,
    pub written: Written,
    pub state: ThreadState,
    /// Whether a click opens and folds it. What a bot says is folded at first.
    pub folds: bool,
    verdict: Option<Verdict>,
}

impl Entry {
    pub fn new(remark: &Remark, reader: &Reader) -> Self {
        let folds = remark.by_bot && !remark.text.trim().is_empty();
        Self {
            id: Some(remark.id.clone()),
            author: remark.author.clone().into(),
            at: remark.at,
            written: reader.read(&remark.text),
            state: ThreadState::new(!folds),
            folds,
            verdict: remark.verdict,
        }
    }

    /// For a review with nothing but its line comments.
    pub fn without_words(author: SharedString, verdict: Option<Verdict>, at: SystemTime) -> Self {
        Self {
            id: None,
            author,
            at,
            written: Written::new(Document::default()),
            state: ThreadState::new(true),
            folds: false,
            verdict,
        }
    }

    /// Starts as one line, unless that's all there is to it.
    pub fn folded(mut self) -> Self {
        self.folds = !self.written.document.blocks.is_empty();
        self.state = ThreadState::new(!self.folds);
        self
    }

    /// Stays open or folded as it `was`.
    pub fn follow(&mut self, was: Self) {
        if self.folds || was.state.is_open() {
            self.state = was.state;
            self.state.rewritten();
        }
        self.written = mem::take(&mut self.written).or_same(was.written);
    }

    pub fn said(&self, now: SystemTime) -> Said {
        let said = self.state.said(0, self.author.clone(), &self.written);
        said.age(age_or_now(now, self.at))
    }

    /// Its verdict has a color only while it `counts`.
    pub fn thread(
        &self,
        id: impl Into<ElementId>,
        counts: bool,
        now: SystemTime,
        width: Pixels,
        cx: &App,
    ) -> Thread {
        Thread::new(id, [self.said(now)], width)
            .open(self.state.is_open())
            .when_some(self.verdict.map(mark), |thread, mark| {
                let colors = &cx.theme().colors;
                let icon = mark.icon(colors);
                let icon = match counts {
                    true => icon,
                    false => icon.color(colors.text_muted),
                };
                thread.mark(icon, mark.deed())
            })
    }
}

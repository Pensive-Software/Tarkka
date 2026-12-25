//! The conflict screen's steps, over the bottom of the panes: back, the conflict to answer next and
//! which one this is. With none left to answer, the next step commits, and takes a rebase on to its
//! next commit.

use components::{Step, StepBar};
use gpui::{Context, SharedString, Window, div, prelude::*};

use super::{BAR_ROOM, ConflictScreen, StepBack, StepForward, files_list};
use crate::{
    editor::ConflictStep,
    project::{CommitStaged, wording::Wording},
    shortcut::shortcut,
    view_callback,
};

impl ConflictScreen {
    /// Returns the label, and a shorter one for where there's less room.
    fn last_step(&self, cx: &Context<Self>) -> Option<[&'static str; 2]> {
        let changes = self.worktree.changes(cx);
        let wording = changes.in_progress.as_ref().map(Wording::of)?;
        Some(match self.is_committing(cx) {
            true => [wording.finishing; 2],
            false => wording.last_step,
        })
    }

    pub(super) fn step_bar(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let (stops, at) = (self.stops(cx), self.at(cx));
        let next = stops.after(at);
        let (label, short): (SharedString, _) = match next {
            None => {
                let [label, short] = self.last_step(cx).unwrap_or_default();
                (label.into(), short)
            }
            Some(next) if next == at => ("Last conflict".into(), "Last"),
            Some(next) if next.file == at.file => ("Next conflict".into(), "Next"),
            Some(next) => {
                let name = self.round.files[next.file].label(&self.round.files);
                (format!("Next: {name}").into(), "Next")
            }
        };
        let forward = match next {
            None => Step::new(label, shortcut(&CommitStaged, cx))
                .works_while_typing(true)
                .enabled(self.can_commit(cx))
                .ready(self.can_commit(cx)),
            Some(next) => Step::new(label, shortcut(&StepForward, cx).filter(|_| next != at))
                .enabled(next != at)
                .ready(self.round.files[at.file].is_settled(&self.worktree, cx)),
        };
        // Until every file is read, there's no telling how many conflicts there are.
        let read = self.round.files.iter().all(|file| file.opened.is_some());
        let place = stops.position(at).filter(|_| read).map(|place| place + 1);
        let [count, short_count] = place.map_or_else(Default::default, |place| {
            let all = stops.count();
            [format!("{place} of {all}"), format!("{place}/{all}")]
        });
        let room = window.viewport_size().width
            - (files_list::WIDTH + BAR_ROOM).to_pixels(window.rem_size());
        let bar = StepBar::new(
            "conflict-steps",
            Step::new("Back", shortcut(&StepBack, cx)).enabled(stops.before(at).is_some()),
            forward.short(short),
            count,
        )
        .short_count(short_count)
        .room(Some(room))
        .typing(self.is_typing(window, cx))
        .on_back(view_callback(cx, |this: &mut Self, _, cx| {
            this.step(ConflictStep::Previous, cx)
        }))
        .on_next(view_callback(
            cx,
            move |this: &mut Self, window, cx| match next {
                None => this.commit(window, cx),
                Some(_) => this.step(ConflictStep::Next, cx),
            },
        ));
        div()
            .absolute()
            .left_0()
            .right_0()
            .bottom(BAR_ROOM / 2.)
            .px(BAR_ROOM / 2.)
            .flex()
            .justify_center()
            .child(bar)
    }
}

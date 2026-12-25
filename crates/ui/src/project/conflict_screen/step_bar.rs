//! The conflict screen's steps, over the bottom of the panes: back, the conflict to answer next and
//! which one this is. With none left to answer, the next step commits, and takes a rebase on to its
//! next commit.

use components::{Step, StepBar};
use gpui::{Context, SharedString, Window, div, prelude::*};

use super::{BAR_ROOM, ConflictScreen, StepBack, StepForward, files_list};
use crate::{editor::ConflictStep, project::CommitStaged, shortcut::shortcut, view_callback};

impl ConflictScreen {
    /// What the step after the last conflict says, and says where there's less room.
    fn last_step(&self, cx: &Context<Self>) -> (SharedString, &'static str) {
        let changes = self.worktree.changes(cx);
        let committing = self.is_committing(cx);
        let (label, short) = match changes.rebasing() {
            None if committing => ("Committing…", "Committing…"),
            None => ("Commit merge", "Commit"),
            Some(_) if committing => ("Continuing…", "Continuing…"),
            Some(rebasing) if rebasing.is_last() => ("Finish rebase", "Finish"),
            Some(_) => ("Continue rebase", "Continue"),
        };
        (label.into(), short)
    }

    pub(super) fn step_bar(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let (stops, at) = (self.stops(cx), self.at(cx));
        let next = stops.after(at);
        let (label, short): (SharedString, _) = match next {
            None => self.last_step(cx),
            Some(next) if next == at => ("Last conflict".into(), "Last"),
            Some(next) if next.file == at.file => ("Next conflict".into(), "Next"),
            Some(next) => {
                let name = self.files[next.file].label(&self.files);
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
                .ready(self.files[at.file].is_settled(&self.worktree, cx)),
        };
        // Until every file is read, there's no telling how many conflicts there are.
        let read = self.files.iter().all(|file| file.opened.is_some());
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

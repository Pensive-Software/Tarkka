//! How the conflict screen shows a file with no lines: what each side has beside the result, with
//! the arrows any conflict has, or one side over the other where there's no room for that.

use components::{
    Answer, AnswerBar, AnswerButtons, ConflictEdge, ConflictEnd, CurrentRow, DiffRow, FilePreview,
    Pane, PaneHeads, PaneRow, ResultBar, SideLabel, StepBar,
};
use gpui::{AnyElement, Context, Div, ElementId, SharedString, Window, div, prelude::*};
use model::ConflictSide;
use theme::{ActiveTheme, Dp, Typeset, dp};

use super::{
    BAR_ROOM, ConflictScreen,
    binary_file::BinaryFile,
    file::{ConflictFile, places},
    files_list,
};
use crate::{editor::side_buttons, view_callback_with};

/// A file with less room than this has its sides one over the other. Pictures need less than the
/// lines of an editor do.
const NARROW: Dp = dp(560.);

const SIDES: [ConflictSide; 2] = [ConflictSide::Ours, ConflictSide::Theirs];

impl ConflictScreen {
    pub(super) fn binary_panes(
        &self,
        file: &ConflictFile,
        binary: &BinaryFile,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let settled = file.is_settled(&self.worktree, cx);
        let names = places(&self.worktree, cx).unwrap_or_default();
        let room = window.viewport_size().width - files_list::WIDTH.to_pixels(window.rem_size());
        let shown = match room < NARROW.to_pixels(window.rem_size()) {
            true => self.stacked(file, binary, settled, names, cx),
            false => self.side_by_side(file, binary, settled, names, cx),
        };
        div()
            .id("binary-file")
            .size_full()
            .overflow_y_scroll()
            .pb(StepBar::height(cx.density()) + BAR_ROOM)
            .child(shown)
            .into_any_element()
    }

    fn side_by_side(
        &self,
        file: &ConflictFile,
        binary: &BinaryFile,
        settled: bool,
        [ours, theirs]: [SharedString; 2],
        cx: &mut Context<Self>,
    ) -> Div {
        let outcome = outcome(binary, settled);
        let answers = SIDES.map(|side| binary.answer(side, settled));
        let edges = |at: &str| {
            let edge = |pane, answer| Some(edge(at, pane, answer));
            [
                edge("ours", answers[0]),
                // Under the result only once something is in it.
                (at == "top" || settled || binary.is_own())
                    .then(|| edge("result", outcome))
                    .flatten(),
                edge("theirs", answers[1]),
            ]
        };
        let none = || [None, None, None];
        let one_deleted = SIDES
            .map(|side| binary.was_deleted_on(side))
            .contains(&true);
        let bar = |side, pane, cx: &mut Context<Self>| {
            let answer = binary.answer(side, settled);
            let did =
                (one_deleted && answer.is_none()).then(|| match binary.was_deleted_on(side) {
                    true => "Deleted",
                    false => "Changed",
                });
            AnswerBar::new(pane, answer, self.binary_buttons(file, side, cx)).note(did)
        };
        let deletes = settled && binary.result(settled).is_none();
        let bars = PaneRow::new(
            bar(ConflictSide::Ours, Pane::Ours, cx),
            ResultBar::new(outcome).note(deletes.then_some("Deletes the file")),
            bar(ConflictSide::Theirs, Pane::Theirs, cx),
        );
        let centered = |shown: AnyElement| div().flex().justify_center().px_2().child(shown);
        let result = binary.result(settled).cloned();
        let result = result.map(|it| centered(FilePreview::new(it).into_any_element()));
        let shown = PaneRow::new(
            centered(side_shown(binary, ConflictSide::Ours, settled, cx)),
            div().children(result),
            centered(side_shown(binary, ConflictSide::Theirs, settled, cx)),
        );
        div()
            .child(PaneHeads::new(ours, file.label(&self.files), theirs))
            .child(bars.edges(edges("top"), none()).current(true))
            .child(shown.edges(none(), edges("bottom")).current(true))
    }

    /// Ours over theirs, under someone's own file while it waits in place of either.
    fn stacked(
        &self,
        file: &ConflictFile,
        binary: &BinaryFile,
        settled: bool,
        names: [SharedString; 2],
        cx: &mut Context<Self>,
    ) -> Div {
        let inset = |shown: AnyElement| div().flex().pl(DiffRow::CONTENT_START).child(shown);
        let own = binary.result(settled).filter(|_| binary.is_own()).cloned();
        let own = own.map(|it| inset(FilePreview::new(it).into_any_element()));
        let sides: Vec<_> = SIDES
            .into_iter()
            .zip(["Ours", "Theirs"])
            .zip(names)
            .map(|((side, called), name)| {
                let answer = binary.answer(side, settled);
                let label = SideLabel::new(called, name, edge("over", called, answer));
                div()
                    .child(label.trailing(self.binary_buttons(file, side, cx).answer(answer)))
                    .child(inset(side_shown(binary, side, settled, cx)))
            })
            .collect();
        let last = binary.answer(ConflictSide::Theirs, settled);
        div().pt_1().child(CurrentRow::new(
            div()
                .children(own)
                .children(sides)
                .child(ConflictEnd::new(edge("under", "Theirs", last))),
        ))
    }

    fn binary_buttons(
        &self,
        file: &ConflictFile,
        side: ConflictSide,
        cx: &mut Context<Self>,
    ) -> AnswerButtons {
        let path = file.path.clone();
        let answers = view_callback_with(cx, move |this: &mut Self, answer, window, cx| {
            window.focus(&this.focus_handle, cx);
            this.answer_binary(&path, side, answer, cx);
            cx.notify();
        });
        side_buttons(0, side).on_answer(move |answer, window, cx| answers(answer, window, cx))
    }
}

/// How the file came out: accepted when there is one, and dismissed when it's deleted. None until
/// it's settled.
fn outcome(binary: &BinaryFile, settled: bool) -> Option<Answer> {
    settled.then(|| match binary.result(settled) {
        Some(_) => Answer::Accepted,
        None => Answer::Dismissed,
    })
}

fn edge(at: &str, pane: &str, answer: Option<Answer>) -> ConflictEdge {
    ConflictEdge::new(
        ElementId::Name(format!("binary-{pane}-{at}").into()),
        answer,
    )
}

/// What `side` has of the file, or that it deleted it.
fn side_shown(
    binary: &BinaryFile,
    side: ConflictSide,
    settled: bool,
    cx: &Context<ConflictScreen>,
) -> AnyElement {
    let Some(preview) = binary.side(side) else {
        return div()
            .py_4()
            .typeset(cx.density().small)
            .text_color(cx.theme().colors.text_faint)
            .child("Deleted the file")
            .into_any_element();
    };
    let dismissed = binary.answer(side, settled) == Some(Answer::Dismissed);
    FilePreview::new(preview.clone())
        .dimmed(dismissed)
        .into_any_element()
}

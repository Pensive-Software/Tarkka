//! The toasts that offer to bring back the worktree's closed terminals until their shells end.

use components::{Toast, Tone};
use gpui::{AnyElement, Context, Entity, Window, div, prelude::*};
use model::{Closing, Terminal, Terminals, UNDO_FOR};

use super::ProjectView;
use crate::{terminal, view_callback};

impl ProjectView {
    /// The one closed last is lowest.
    pub(super) fn closed_terminals(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let terminals = Terminals::try_global(cx)?;
        let list = terminals.read(cx);
        let toasts: Vec<Toast> = list
            .closing_in(&self.worktree.path, cx)
            .map(|closing| Self::closed_terminal(&terminals, closing, cx))
            .collect();
        if toasts.is_empty() {
            return None;
        }
        let corner = div()
            .absolute()
            .right_3()
            .bottom_3()
            .flex()
            .flex_col()
            .items_end()
            .gap_2()
            .children(toasts);
        Some(corner.into_any_element())
    }

    /// The pointer on it holds its time. While that runs, the toast's timer line draws this view
    /// again each frame, which keeps the seconds in its note right too.
    fn closed_terminal(
        terminals: &Entity<Terminals>,
        closing: &Closing,
        cx: &Context<Self>,
    ) -> Toast {
        let (terminal, countdown) = (closing.terminal().clone(), closing.countdown());
        let id = ("closed-terminal", terminal.entity_id().as_u64() as usize);
        let title = format!("Closed {}", terminal::title(terminal.read(cx)));
        let left = match countdown.seconds_left(cx) {
            1 => "1 second".to_string(),
            seconds => format!("{seconds} seconds"),
        };
        let undo = terminal.clone();
        let (end, hold) = (terminals.clone(), terminals.clone());
        let held = terminal.clone();
        Toast::new(id, Tone::Neutral, title)
            .counting_note(format!("Its shell stops in {left}"))
            .timer(UNDO_FOR, countdown.left(), countdown.running_since())
            .action(
                "Undo",
                view_callback(cx, move |this: &mut Self, window, cx| {
                    this.reopen_terminal(undo.clone(), window, cx)
                }),
            )
            .on_close(move |_, cx| end.update(cx, |terminals, cx| terminals.end(&terminal, cx)))
            .on_hover(move |hovered, _, cx| {
                hold.update(cx, |terminals, cx| {
                    terminals.hold_closing(&held, hovered, cx)
                })
            })
    }

    pub(super) fn reopen_terminal(
        &mut self,
        terminal: Entity<Terminal>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        Terminals::global(cx).update(cx, |terminals, cx| terminals.reopen(&terminal, cx));
        (self.main_view).update(cx, |main_view, cx| {
            main_view.show_terminal(terminal, window, cx)
        });
    }
}

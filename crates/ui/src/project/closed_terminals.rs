//! The toasts that offer to bring back the worktree's closed terminals until their shells end.

use components::{Toast, Tone};
use gpui::{AnyElement, Context, Entity, Window, div, prelude::*};
use model::{Terminal, Terminals, UNDO_FOR};

use super::ProjectView;
use crate::{terminal, view_callback};

impl ProjectView {
    /// The worktree's closed terminals' toasts at the view's bottom right, the one closed last
    /// lowest.
    pub(super) fn closed_terminals(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let terminals = Terminals::try_global(cx)?;
        let list = terminals.read(cx);
        let now = list.now();
        let closing: Vec<(Entity<Terminal>, f32, bool)> = list
            .closing_in(&self.worktree.path, cx)
            .map(|closing| {
                let left = closing.left_at(now).as_secs_f32() / UNDO_FOR.as_secs_f32();
                (closing.terminal().clone(), left, closing.held())
            })
            .collect();
        if closing.is_empty() {
            return None;
        }
        if closing.iter().any(|(_, _, held)| !held) {
            window.request_animation_frame();
        }
        let toasts: Vec<Toast> = closing
            .into_iter()
            .map(|(terminal, left, _)| self.closed_terminal(&terminals, terminal, left, cx))
            .collect();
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

    /// Undo shows it again, the x ends its shell now, and the pointer on it holds its time.
    fn closed_terminal(
        &self,
        terminals: &Entity<Terminals>,
        terminal: Entity<Terminal>,
        left: f32,
        cx: &mut Context<Self>,
    ) -> Toast {
        let id = ("closed-terminal", terminal.entity_id().as_u64() as usize);
        let title = format!("Closed {}", terminal::title(terminal.read(cx)));
        let note = format!("Its shell stops in {} seconds", UNDO_FOR.as_secs());
        let undo = terminal.clone();
        let (end, hold) = (terminals.clone(), terminals.clone());
        let held = terminal.clone();
        Toast::new(id, Tone::Neutral, title)
            .note(note)
            .timer(left)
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

    /// Closes the shown tab, as its x does.
    #[cfg(feature = "mocks")]
    pub(crate) fn close_shown_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(index) = self.half.tabs.selected_index() {
            self.close_tab(index, window, cx);
        }
    }

    fn reopen_terminal(
        &mut self,
        terminal: Entity<Terminal>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        Terminals::global(cx).update(cx, |terminals, cx| terminals.reopen(&terminal, cx));
        self.show_terminal(terminal, window, cx);
    }
}

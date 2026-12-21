//! The title bar's Terminal button for the worktree shown: the terminals its menu lists, and
//! showing, starting or ending them from it.

use components::{TerminalAction, TerminalButton, TerminalChoice};
use gpui::{Context, Entity};
use model::{Terminal, Terminals};

use super::{ButtonMenu, Tarkka, screen::ShownProject};
use crate::{
    popover::{self, PopoverHost},
    terminal, view_callback, view_callback_with,
};

impl Tarkka {
    /// The Terminal button for the worktree `shown`, unless no shell can run here.
    pub(super) fn terminal_button(
        &self,
        shown: &ShownProject,
        cx: &Context<Self>,
    ) -> Option<TerminalButton> {
        let terminals = Terminals::try_global(cx)?;
        let terminals = terminals.read(cx);
        if !terminals.available() {
            return None;
        }
        let view = shown.view.read(cx);
        let main_view = view.main_view().clone();
        let showing = main_view.read(cx).shown_terminal(cx);
        let listed: Vec<Entity<Terminal>> = terminals.in_worktree(view.worktree()).to_vec();
        let choices = (listed.iter())
            .map(|listed| TerminalChoice {
                title: terminal::title(listed.read(cx)),
                shown: showing.as_ref() == Some(listed),
            })
            .collect();
        let button = TerminalButton::new(self.shown_branch(cx), choices)
            .opened(self.button_menu.opened(&ButtonMenu::Terminals))
            .on_open(view_callback(cx, |this: &mut Self, window, cx| {
                this.open_popover(ButtonMenu::Terminals, window, cx)
            }))
            .on_close(popover::dismiss(cx))
            .on_action(view_callback_with(
                cx,
                move |this: &mut Self, action: TerminalAction, window, cx| {
                    let shows = !matches!(action, TerminalAction::End(_));
                    if shows && this.settings.is_some() {
                        this.close_settings(window, cx);
                    }
                    main_view.update(cx, |main_view, cx| match action {
                        TerminalAction::Show => main_view.show_last_terminal(window, cx),
                        TerminalAction::New => main_view.open_terminal(window, cx),
                        TerminalAction::Choose(index) => {
                            if let Some(terminal) = listed.get(index) {
                                main_view.show_terminal(terminal.clone(), window, cx)
                            }
                        }
                        TerminalAction::End(index) => {
                            if let Some(terminal) = listed.get(index) {
                                main_view.end_terminal(terminal, cx)
                            }
                        }
                    });
                },
            ));
        Some(button)
    }
}

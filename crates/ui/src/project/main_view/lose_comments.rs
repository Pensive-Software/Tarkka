//! Closing the pages the user picked, which saves their comments first, and asks when it can't.

use components::WarningDialog;
use gpui::{AnyElement, App, Context, Entity, Window};

use super::{MainView, tabs::TabId};
use crate::{
    popover::{self, ClosePopover, Popover, PopoverHost},
    reading::ReadingView,
    shortcut::shortcut,
    view_callback,
};

/// The tabs picked to close, while the dialog asks about the comments that would be lost.
pub(crate) struct LoseComments {
    tabs: Vec<TabId>,
}

impl PopoverHost<LoseComments> for MainView {
    fn popover(&mut self) -> &mut Popover<LoseComments> {
        &mut self.lose_comments
    }
}

impl MainView {
    /// Closes `tabs` once the comments on their pages are saved, or asks when they can't be.
    pub(super) fn save_comments_then_close(
        &mut self,
        tabs: Vec<TabId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let unsaved = self.unsaved_comments_in(&tabs, cx);
        if unsaved.is_empty() {
            return self.save_then_close(tabs, window, cx);
        }
        let saving: Vec<_> = (unsaved.iter())
            .map(|(page, _)| page.update(cx, |page, cx| page.save_now(cx)))
            .collect();
        cx.spawn_in(window, async move |this, cx| {
            for page in saving {
                page.await;
            }
            this.update_in(cx, |this, window, cx| {
                match this.unsaved_comments_in(&tabs, cx).is_empty() {
                    true => this.save_then_close(tabs, window, cx),
                    false => this.open_popover(LoseComments { tabs }, window, cx),
                }
            })
            .ok();
        })
        .detach();
    }

    /// The pages among `tabs` with comments that closing them would lose, and how many.
    fn unsaved_comments_in(&self, tabs: &[TabId], cx: &App) -> Vec<(Entity<ReadingView>, usize)> {
        let pages = self.half.tabs.iter().filter(|tab| tabs.contains(&tab.id()));
        let pages = pages.filter_map(|tab| tab.item_view::<ReadingView>());
        let unsaved = pages.map(|page| {
            let unsaved = page.read(cx).unsaved_comments(cx);
            (page, unsaved)
        });
        unsaved.filter(|(_, unsaved)| *unsaved > 0).collect()
    }

    fn close_anyway(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tabs) = self.lose_comments.key().map(|closing| closing.tabs.clone()) else {
            return;
        };
        PopoverHost::<LoseComments>::close_popover(self, window, cx);
        self.save_then_close(tabs, window, cx);
    }

    /// The dialog over the window while it asks. Cancel, Escape or a click beside it keeps every
    /// tab open.
    pub(super) fn lose_comments_dialog(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (closing, opened) = self.lose_comments.shown()?;
        let unsaved = self.unsaved_comments_in(&closing.tabs, cx);
        let pages: Vec<_> = (unsaved.iter())
            .map(|(page, _)| page.read(cx).title())
            .collect();
        let (title, text) = match unsaved.iter().map(|(_, unsaved)| unsaved).sum() {
            0 => return None,
            1 => (
                "Close and lose your comment?".to_owned(),
                "It isn't sent, and Tarkka couldn't save it.",
            ),
            count => (
                format!("Close and lose {count} comments?"),
                "They aren't sent, and Tarkka couldn't save them.",
            ),
        };
        let dialog = WarningDialog::new(
            "lose-comments",
            title,
            pages.join(", "),
            text,
            "Close anyway",
        )
        .cancel_keys(shortcut(&ClosePopover, cx))
        .on_cancel(popover::dismiss::<LoseComments, _>(cx))
        .on_confirm(view_callback(cx, Self::close_anyway));
        Some(popover::modal::<LoseComments, _>(
            dialog,
            opened,
            self.worktree.scope(),
            window,
            cx,
        ))
    }
}

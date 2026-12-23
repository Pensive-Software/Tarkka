//! Closing the pages the user picked, which keeps their comments first, and asks when it can't.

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
pub(crate) struct UnkeptClose {
    tabs: Vec<TabId>,
}

impl PopoverHost<UnkeptClose> for MainView {
    fn popover(&mut self) -> &mut Popover<UnkeptClose> {
        &mut self.unkept_close
    }
}

impl MainView {
    /// Closes `tabs` once the comments on their pages are kept, or asks when they can't be.
    pub(super) fn keep_then_close(
        &mut self,
        tabs: Vec<TabId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let unkept = self.unkept_in(&tabs, cx);
        if unkept.is_empty() {
            return self.save_then_close(tabs, window, cx);
        }
        let keeping: Vec<_> = (unkept.iter())
            .map(|(page, _)| page.update(cx, |page, cx| page.keep_now(cx)))
            .collect();
        cx.spawn_in(window, async move |this, cx| {
            for page in keeping {
                page.await;
            }
            this.update_in(cx, |this, window, cx| {
                match this.unkept_in(&tabs, cx).is_empty() {
                    true => this.save_then_close(tabs, window, cx),
                    false => this.open_popover(UnkeptClose { tabs }, window, cx),
                }
            })
            .ok();
        })
        .detach();
    }

    /// The pages among `tabs` with comments that closing them would lose, and how many.
    fn unkept_in(&self, tabs: &[TabId], cx: &App) -> Vec<(Entity<ReadingView>, usize)> {
        let pages = self.half.tabs.iter().filter(|tab| tabs.contains(&tab.id()));
        let pages = pages.filter_map(|tab| tab.item_view::<ReadingView>());
        let unkept = pages.map(|page| {
            let unkept = page.read(cx).unkept(cx);
            (page, unkept)
        });
        unkept.filter(|(_, unkept)| *unkept > 0).collect()
    }

    fn close_unkept(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tabs) = self.unkept_close.key().map(|closing| closing.tabs.clone()) else {
            return;
        };
        PopoverHost::<UnkeptClose>::close_popover(self, window, cx);
        self.save_then_close(tabs, window, cx);
    }

    /// The dialog over the window while it asks. Cancel, Escape or a click beside it keeps every
    /// tab open.
    pub(super) fn unkept_close_dialog(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (closing, opened) = self.unkept_close.shown()?;
        let unkept = self.unkept_in(&closing.tabs, cx);
        let pages: Vec<_> = (unkept.iter())
            .map(|(page, _)| page.read(cx).title())
            .collect();
        let (title, text) = match unkept.iter().map(|(_, unkept)| unkept).sum() {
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
            "unkept-close",
            title,
            pages.join(", "),
            text,
            "Close anyway",
        )
        .cancel_keys(shortcut(&ClosePopover, cx))
        .on_cancel(popover::dismiss::<UnkeptClose, _>(cx))
        .on_confirm(view_callback(cx, Self::close_unkept));
        Some(popover::modal::<UnkeptClose, _>(
            dialog,
            opened,
            self.worktree.scope(),
            window,
            cx,
        ))
    }
}

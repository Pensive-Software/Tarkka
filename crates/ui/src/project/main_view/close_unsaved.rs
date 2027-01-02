//! Closing the tabs the user picked, and under Manual saving asking first what to do with the
//! edits that aren't saved in their files: save them, or throw them away.

use gpui::{AnyElement, App, Context, Entity, Focusable, Window};
use model::{Document, Unpicked};

use super::{
    MainView, MainViewEvent,
    left::recent_view,
    tabs::{Tab, TabId},
};
use crate::{
    editor::{SAVE, SaveMode},
    popover::{self, ClosePopover, Popover, PopoverHost},
    project::unsaved_files::UnsavedFiles,
    shortcut::shortcut,
    view_callback,
};

pub(crate) struct UnsavedClose {
    pub(super) tabs: Vec<TabId>,
}

impl PopoverHost<UnsavedClose> for MainView {
    fn popover(&mut self) -> &mut Popover<UnsavedClose> {
        &mut self.unsaved_close
    }
}

impl MainView {
    /// Under Manual saving, asks first if any of the files has unsaved edits.
    pub(in crate::project) fn close_tabs_by_hand(
        &mut self,
        close: impl Fn(&Tab, &App) -> bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tabs: Vec<TabId> = (self.halves.used().tabs.iter())
            .filter(|tab| close(tab, cx))
            .map(Tab::id)
            .collect();
        let manual = SAVE.get_in(self.worktree.scope(), cx) == SaveMode::Manual;
        if manual && !self.unsaved_in(&tabs, cx).is_empty() {
            self.open_popover(UnsavedClose { tabs }, window, cx);
        } else {
            self.close_now(&tabs, window, cx);
        }
    }

    fn unsaved_in(&self, tabs: &[TabId], cx: &App) -> Vec<(TabId, Entity<Document>)> {
        let files = self.halves.used().tabs.iter().filter_map(|tab| match tab {
            Tab::File(file) if tabs.contains(&tab.id()) && file.unsaved(cx) => {
                Some((tab.id(), file.opened.document()?.clone()))
            }
            _ => None,
        });
        files.collect()
    }

    /// When what the half showed had the focus, what it shows next takes it.
    fn close_now(&mut self, tabs: &[TabId], window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.shown_focus(cx);
        let page = self.halves.used().tabs.selected_file();
        let page = page.and_then(|tab| Some(tab.page.as_ref()?.focus_handle(cx)));
        let focused = (page.into_iter().chain([shown]))
            .any(|focus| focus != self.focus_handle && focus.contains_focused(window, cx));
        let closed = (self.halves.tabs())
            .filter(|tab| tabs.contains(&tab.id()))
            .filter_map(|tab| recent_view(tab, cx));
        cx.emit(MainViewEvent::ClosedByHand(closed.collect()));
        self.close_tabs(|tab, _| tabs.contains(&tab.id()), cx);
        if self.halves.used().tabs.selected().is_none() {
            self.unpicked = Unpicked::ClosedAll;
        }
        if focused {
            // The focus is placed, so a join's wait for it to be lost is over.
            self.joined = false;
            window.focus(&self.shown_focus(cx), cx);
        }
    }

    /// Gives back the tabs the dialog asked about.
    fn answered(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Vec<TabId>> {
        let tabs = self.unsaved_close.key()?.tabs.clone();
        PopoverHost::<UnsavedClose>::close_popover(self, window, cx);
        Some(tabs)
    }

    /// A tab whose save fails stays open, and the failure is reported as any failed save is.
    fn save_and_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tabs) = self.answered(window, cx) else {
            return;
        };
        let unsaved = self.unsaved_in(&tabs, cx);
        let saved: Vec<TabId> = (tabs.into_iter())
            .filter(|tab| unsaved.iter().all(|(unsaved, _)| unsaved != tab))
            .collect();
        self.close_now(&saved, window, cx);
        for (tab, document) in unsaved {
            let saving = document.update(cx, |document, cx| document.saved(cx));
            cx.spawn_in(window, async move |this, cx| {
                if saving.await {
                    this.update_in(cx, |this, window, cx| this.close_now(&[tab], window, cx))
                        .ok();
                }
            })
            .detach();
        }
    }

    fn close_without_saving(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tabs) = self.answered(window, cx) else {
            return;
        };
        for (_, document) in self.unsaved_in(&tabs, cx) {
            // Another window on the same worktree may keep the document open.
            document.update(cx, Document::revert).detach();
        }
        self.close_now(&tabs, window, cx);
    }

    pub(in crate::project) fn unsaved_close_dialog(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (closing, opened) = self.unsaved_close.shown()?;
        let unsaved = self.unsaved_in(&closing.tabs, cx);
        let paths = unsaved.iter().map(|(_, document)| document.read(cx).path());
        let files = UnsavedFiles::new(paths.map(Into::into).collect())?;
        let dialog = files
            .ask_to_save("unsaved-close", "closing", None)
            .cancel_keys(shortcut(&ClosePopover, cx))
            .on_cancel(popover::dismiss::<UnsavedClose, _>(cx))
            .on_confirm(view_callback(cx, Self::save_and_close))
            .on_discard("Don't save", view_callback(cx, Self::close_without_saving));
        Some(popover::modal::<UnsavedClose, _>(
            dialog,
            opened,
            self.worktree.scope(),
            window,
            cx,
        ))
    }
}

//! Closing the tabs the user picked, and under Manual saving asking first what to do with the
//! edits that aren't saved in their files: save them, or throw them away.

use components::WarningDialog;
use gpui::{AnyElement, App, Context, Entity, SharedString, Window};
use model::Document;

use super::{
    MainView,
    tabs::{Tab, TabId},
};
use crate::{
    editor::{SAVE, SaveMode},
    popover::{self, ClosePopover, Popover, PopoverHost},
    shortcut::shortcut,
    view_callback,
};

/// The tabs picked to close, while the dialog asks about the unsaved edits in some of them.
pub(crate) struct UnsavedClose {
    tabs: Vec<TabId>,
}

impl PopoverHost<UnsavedClose> for MainView {
    fn popover(&mut self) -> &mut Popover<UnsavedClose> {
        &mut self.unsaved_close
    }
}

impl MainView {
    /// Closes the tabs `close` picks, as the user asked, leaving the main view empty once none is
    /// left. Under Manual saving, asks first if any of their files has unsaved edits.
    pub(in crate::project) fn close_tabs_by_hand(
        &mut self,
        close: impl Fn(&Tab, &App) -> bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tabs: Vec<TabId> = (self.half.tabs.iter())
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

    /// The documents among `tabs` that have unsaved edits, by their tab.
    fn unsaved_in(&self, tabs: &[TabId], cx: &App) -> Vec<(TabId, Entity<Document>)> {
        let files = self.half.tabs.iter().filter_map(|tab| match tab {
            Tab::File(file) if tabs.contains(&tab.id()) && file.unsaved(cx) => {
                Some((tab.id(), file.opened.document()?.clone()))
            }
            _ => None,
        });
        files.collect()
    }

    /// Closes `tabs`. When what the half showed had the focus, what it shows next takes it.
    fn close_now(&mut self, tabs: &[TabId], window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.shown_focus(cx);
        let focused = shown != self.focus_handle && shown.contains_focused(window, cx);
        self.close_tabs(|tab, _| tabs.contains(&tab.id()), cx);
        self.emptied = self.half.tabs.selected().is_none();
        if focused {
            // The focus is placed, so a join's wait for it to be lost is over.
            self.joined = false;
            window.focus(&self.shown_focus(cx), cx);
        }
    }

    /// Closes the dialog, and gives back the tabs it asked about.
    fn answered(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Vec<TabId>> {
        let tabs = self.unsaved_close.key()?.tabs.clone();
        PopoverHost::<UnsavedClose>::close_popover(self, window, cx);
        Some(tabs)
    }

    /// Closes the saved tabs at once, and each unsaved one once its file is saved. One whose save
    /// fails stays open, and the failure is reported as any failed save is.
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

    /// Throws away the unsaved edits, so each file is as it is on disk, then closes the tabs.
    fn close_without_saving(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tabs) = self.answered(window, cx) else {
            return;
        };
        for (_, document) in self.unsaved_in(&tabs, cx) {
            document.update(cx, |document, cx| {
                document.discard_edits(cx);
                // For a window on the same worktree that keeps the document open.
                document.reload(cx);
            });
        }
        self.close_now(&tabs, window, cx);
    }

    /// Types in the files of the tabs at `typed` once they're open, then asks about closing the
    /// tabs at `closing`, as closing them under Manual saving does.
    #[cfg(feature = "mocks")]
    pub fn ask_to_close(
        &mut self,
        typed: &'static [usize],
        closing: &'static [usize],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.ask_once_open(typed, closing, window, cx) {
            return;
        }
        let mut asked = false;
        let this = cx.entity();
        cx.observe_in(&this, window, move |this, _, window, cx| {
            asked = asked || this.ask_once_open(typed, closing, window, cx);
        })
        .detach();
    }

    /// [`Self::ask_to_close`], if the files are open yet.
    #[cfg(feature = "mocks")]
    fn ask_once_open(
        &mut self,
        typed: &[usize],
        closing: &[usize],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let documents: Option<Vec<_>> = (typed.iter())
            .map(|&index| match self.half.tabs.get(index)? {
                Tab::File(file) => file.opened.document().cloned(),
                Tab::Item(_) => None,
            })
            .collect();
        let Some(documents) = documents else {
            return false;
        };
        for document in documents {
            document.update(cx, |document, cx| document.edit(0..0, "// TODO: ", cx));
        }
        let tabs = (closing.iter())
            .filter_map(|&index| self.half.tabs.get(index).map(Tab::id))
            .collect();
        self.open_popover(UnsavedClose { tabs }, window, cx);
        true
    }

    /// The dialog over the window while it asks. Cancel, Escape or a click beside it keeps every
    /// tab open.
    pub(in crate::project) fn unsaved_close_dialog(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (closing, opened) = self.unsaved_close.shown()?;
        let unsaved = self.unsaved_in(&closing.tabs, cx);
        let paths: Vec<_> = (unsaved.iter())
            .map(|(_, document)| document.read(cx).key().path.clone())
            .collect();
        let name = |path: &std::path::PathBuf| {
            let name = path.file_name().unwrap_or(path.as_os_str());
            name.to_string_lossy().into_owned()
        };
        let (title, subject, text, save): (String, SharedString, String, String) = match &paths[..]
        {
            [] => return None,
            [path] => (
                format!("Save {} before closing?", name(path)),
                path.display().to_string().into(),
                "Its edits aren't saved. Don't save throws them away and leaves the file as it \
                 is on disk."
                    .into(),
                "Save".into(),
            ),
            paths => {
                let names: Vec<_> = paths.iter().map(name).collect();
                let all = match paths.len() {
                    2 => "both".to_owned(),
                    count => format!("all {count}"),
                };
                let others = if closing.tabs.len() > paths.len() {
                    " The other tabs close either way."
                } else {
                    ""
                };
                (
                    format!("Save {} files before closing?", paths.len()),
                    names.join(", ").into(),
                    format!(
                        "Their edits aren't saved. Don't save throws away the edits in {all} \
                         and leaves the files as they are on disk.{others}"
                    ),
                    format!("Save {all}"),
                )
            }
        };
        let dialog = WarningDialog::new("unsaved-close", title, subject, text, save)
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

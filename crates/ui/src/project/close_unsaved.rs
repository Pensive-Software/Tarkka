//! Closing the tabs the user picked, and under Manual saving asking first what to do with the
//! edits that aren't saved in their files: save them, or throw them away.

use components::WarningDialog;
use gpui::{AnyElement, App, Context, Entity, SharedString, Window};
use model::Document;

use super::{
    ProjectView,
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

impl PopoverHost<UnsavedClose> for ProjectView {
    fn popover(&mut self) -> &mut Popover<UnsavedClose> {
        &mut self.unsaved_close
    }
}

impl ProjectView {
    /// Closes the tabs `close` picks, as the user asked, leaving the main view empty once none is
    /// left. Under Manual saving, asks first if any of their files has unsaved edits.
    pub(super) fn close_tabs_by_hand(
        &mut self,
        close: impl Fn(&Tab, &App) -> bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tabs: Vec<TabId> = (self.half.tabs.iter())
            .filter(|tab| close(tab, cx))
            .map(Tab::id)
            .collect();
        let manual = SAVE.get_in(self.scope(), cx) == SaveMode::Manual;
        if manual && !self.unsaved_in(&tabs, cx).is_empty() {
            self.open_popover(UnsavedClose { tabs }, window, cx);
        } else {
            self.close_now(&tabs, cx);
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

    fn close_now(&mut self, tabs: &[TabId], cx: &mut Context<Self>) {
        self.close_tabs(|tab, _| tabs.contains(&tab.id()), cx);
        self.emptied = self.half.tabs.selected().is_none();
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
        self.close_now(&saved, cx);
        for (tab, document) in unsaved {
            let saving = document.update(cx, |document, cx| document.saved(cx));
            cx.spawn(async move |this, cx| {
                if saving.await {
                    this.update(cx, |this, cx| this.close_now(&[tab], cx)).ok();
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
        self.close_now(&tabs, cx);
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
    pub(super) fn unsaved_close_dialog(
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
            self.scope(),
            window,
            cx,
        ))
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use gpui::{Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext};
    use model::{FileKey, GitBackend as _, Version, fixtures::TARKKA_ROOT};

    use super::*;
    use crate::test_support::{click, project_window_on};

    /// A project window under `save`, with its first file open in the one tab and typed in.
    async fn typed_in(
        save: SaveMode,
        cx: &mut TestAppContext,
    ) -> (
        Entity<ProjectView>,
        FileKey,
        std::sync::Arc<model::fixtures::FakeGit>,
        &mut VisualTestContext,
    ) {
        let (view, _, git, cx) = project_window_on(Default::default(), TARKKA_ROOT, cx).await;
        cx.update(|_, cx| SAVE.set(save, cx));
        let key = view.read_with(cx, |view, _| view.selected().cloned().unwrap());
        view.update(cx, |view, cx| {
            let document = view.worktree_state.read(cx).document(&key).unwrap();
            document.update(cx, |document, cx| document.edit(0..0, "// ", cx));
        });
        cx.run_until_parked();
        (view, key, git, cx)
    }

    fn middle_click_first_tab(cx: &mut VisualTestContext) {
        let tab = cx.debug_bounds("tab-0").expect("the tab is drawn");
        cx.simulate_mouse_down(tab.center(), MouseButton::Middle, Modifiers::none());
        cx.simulate_mouse_up(tab.center(), MouseButton::Middle, Modifiers::none());
        cx.run_until_parked();
    }

    fn answer(button: &'static str, cx: &mut VisualTestContext) {
        let button = cx.debug_bounds(button).expect("the dialog is drawn");
        click(cx, button.center());
        cx.run_until_parked();
    }

    fn tab_count(view: &Entity<ProjectView>, cx: &mut VisualTestContext) -> usize {
        view.read_with(cx, |view, _| view.half.tabs.len())
    }

    fn typed_on_disk(git: &model::fixtures::FakeGit, key: &FileKey) -> bool {
        match git.read_file(Path::new(TARKKA_ROOT), &key.path).unwrap() {
            Version::Text(text) => text.starts_with("// "),
            version => panic!("expected text, found {version:?}"),
        }
    }

    fn unsaved(view: &Entity<ProjectView>, key: &FileKey, cx: &mut VisualTestContext) -> bool {
        view.read_with(cx, |view, cx| {
            let document = view.worktree_state.read(cx).document(key);
            document.is_some_and(|document| document.read(cx).is_dirty())
        })
    }

    #[gpui::test]
    async fn under_manual_saving_save_saves_the_file_then_closes_its_tab(cx: &mut TestAppContext) {
        let (view, key, git, cx) = typed_in(SaveMode::Manual, cx).await;
        middle_click_first_tab(cx);
        assert_eq!(tab_count(&view, cx), 1);
        answer("confirm-warning", cx);
        assert!(typed_on_disk(&git, &key));
        assert_eq!(tab_count(&view, cx), 0);
    }

    #[gpui::test]
    async fn a_tab_whose_save_stops_stays_open_with_its_edits(cx: &mut TestAppContext) {
        let (view, key, git, cx) = typed_in(SaveMode::Manual, cx).await;
        // Someone else changed the file, so saving would overwrite them.
        (git.write_file(Path::new(TARKKA_ROOT), &key.path, "elsewhere")).unwrap();
        middle_click_first_tab(cx);
        answer("confirm-warning", cx);
        assert_eq!(tab_count(&view, cx), 1);
        assert!(unsaved(&view, &key, cx));
    }

    #[gpui::test]
    async fn dont_save_throws_the_edits_away_and_closes_the_tab(cx: &mut TestAppContext) {
        let (view, key, git, cx) = typed_in(SaveMode::Manual, cx).await;
        middle_click_first_tab(cx);
        answer("discard-warning", cx);
        assert_eq!(tab_count(&view, cx), 0);
        assert!(!typed_on_disk(&git, &key));
        assert!(!unsaved(&view, &key, cx));
    }

    #[gpui::test]
    async fn escape_keeps_the_tab_and_its_edits(cx: &mut TestAppContext) {
        let (view, key, _, cx) = typed_in(SaveMode::Manual, cx).await;
        middle_click_first_tab(cx);
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(cx.debug_bounds("confirm-warning").is_none());
        assert_eq!(tab_count(&view, cx), 1);
        assert!(unsaved(&view, &key, cx));
    }

    #[gpui::test]
    async fn under_auto_saving_closing_saves_without_asking(cx: &mut TestAppContext) {
        let (view, key, git, cx) = typed_in(SaveMode::Auto, cx).await;
        middle_click_first_tab(cx);
        assert!(cx.debug_bounds("confirm-warning").is_none());
        assert_eq!(tab_count(&view, cx), 0);
        assert!(typed_on_disk(&git, &key));
    }
}

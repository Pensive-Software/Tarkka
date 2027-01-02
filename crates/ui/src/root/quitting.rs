//! Closing the last window, which quits, or quitting to install an update: it saves the edits that
//! Auto saving hasn't yet, and asks first about those that quitting would lose, then about the
//! comments and reviews it would.

pub(super) mod comments;

use std::path::Path;

use components::WarningDialog;
use futures::future;
use gpui::{AnyElement, App, Context, Entity, SharedString, Window};
use model::{Document, Projects, UnsavedWorktree};
use settings::Scope;

use self::comments::Unsent;
use super::Tarkka;
use crate::{
    editor::{SAVE, SaveMode},
    popover::{self, ClosePopover, Popover, PopoverHost},
    project::unsaved_files::UnsavedFiles,
    shortcut::shortcut,
    view_callback,
};

/// How the window is being left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Leaving {
    /// It closes, which only quits when it's the last one.
    Close,
    /// Every window closes and the new Tarkka starts.
    Update,
}

impl Leaving {
    fn act(self) -> &'static str {
        match self {
            Self::Close => "Quit",
            Self::Update => "Update",
        }
    }

    fn acting(self) -> &'static str {
        match self {
            Self::Close => "quitting",
            Self::Update => "updating",
        }
    }
}

/// What the dialog asks, and how the window is left after.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Quitting {
    pub leaving: Leaving,
    pub asks: Asks,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Asks {
    /// Whether to save the edits under Manual saving.
    Unsaved,
    /// Whether to quit though edits couldn't be saved. Once the user gave up those under Manual
    /// saving, it's only about the ones under Auto.
    Failed { gave_up_manual: bool },
    /// Whether to copy the comments and reviews that weren't sent.
    Comments,
    /// Whether to leave now that these are copied.
    Copied(Unsent),
    /// Whether to update though that closes another Tarkka, whose unsaved edits it can't see.
    Another,
}

impl PopoverHost<Quitting> for Tarkka {
    fn popover(&mut self) -> &mut Popover<Quitting> {
        &mut self.quitting
    }
}

/// Closes the window, unless it has to ask or save first.
pub(crate) fn close_window(window: &mut Window, cx: &mut App) {
    if may_close(window, cx) {
        window.remove_window();
    }
}

/// Whether the window can close now. When it can't, it saves or asks, and closes once that's done.
pub(super) fn may_close(window: &mut Window, cx: &mut App) -> bool {
    match window.root::<Tarkka>().flatten() {
        Some(tarkka) => tarkka.update(cx, |tarkka, cx| {
            tarkka.may_leave(Leaving::Close, window, cx)
        }),
        None => true,
    }
}

/// Saves the open tabs as the app quits. Saves what Auto saving hasn't yet too, for a quit that closes
/// no window first, such as from the macOS Dock. It can't ask about the edits under Manual saving, so
/// those are lost.
pub fn save_on_quit(projects: Entity<Projects>, cx: &mut App) {
    cx.on_app_quit(move |cx| {
        let unsaved = projects.read(cx).every_unsaved_file(cx).into_iter();
        let auto = unsaved.filter(|it| !saves_by_hand(it, cx));
        let saves = auto.flat_map(|it| it.files);
        let saves: Vec<_> = saves
            .map(|document| document.read(cx).save_at_quit(cx))
            .chain([projects.read(cx).save_tabs_at_quit(cx)])
            .collect();
        async move {
            future::join_all(saves).await;
        }
    })
    .detach();
}

fn saves_by_hand(unsaved: &UnsavedWorktree, cx: &App) -> bool {
    let scope = unsaved.project.map_or(Scope::Everywhere, Scope::Project);
    SAVE.get_in(scope, cx) == SaveMode::Manual
}

fn files(unsaved: Vec<UnsavedWorktree>) -> Vec<Entity<Document>> {
    unsaved.into_iter().flat_map(|it| it.files).collect()
}

impl Tarkka {
    /// Whether nothing is left to save or ask about. Otherwise it does that, and leaves after.
    pub(super) fn may_leave(
        &mut self,
        leaving: Leaving,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // The projects keep unsaved edits, so another window can still open them, and the last one
        // asks about them.
        if leaving == Leaving::Close && cx.windows().len() > 1 {
            return true;
        }
        let unsaved = self.projects.read(cx).every_unsaved_file(cx);
        let (manual, auto): (Vec<_>, Vec<_>) =
            unsaved.into_iter().partition(|it| saves_by_hand(it, cx));
        if !manual.is_empty() {
            let asks = Asks::Unsaved;
            self.ask_before_quitting(Quitting { leaving, asks }, window, cx);
        } else if !auto.is_empty() {
            self.save_and_leave(leaving, files(auto), false, window, cx);
        } else {
            return !self.ask_about_comments(leaving, window, cx);
        }
        false
    }

    /// Leaves without saving or asking.
    pub(super) fn leave(&mut self, leaving: Leaving, window: &mut Window, cx: &mut Context<Self>) {
        match leaving {
            Leaving::Close => window.remove_window(),
            Leaving::Update => self.install_update(window, cx),
        }
    }

    /// Leaves, unless it has to ask about comments. No files are left to ask about.
    fn leave_past_files(&mut self, leaving: Leaving, window: &mut Window, cx: &mut Context<Self>) {
        if !self.ask_about_comments(leaving, window, cx) {
            self.leave(leaving, window, cx);
        }
    }

    pub(super) fn ask_before_quitting(
        &mut self,
        asking: Quitting,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // It can be minimized, and closed from the taskbar.
        window.activate_window();
        self.open_popover(asking, window, cx);
    }

    /// Leaves once `documents` are saved, or asks again about those that can't be.
    fn save_and_leave(
        &mut self,
        leaving: Leaving,
        documents: Vec<Entity<Document>>,
        gave_up_manual: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let saves = documents
            .into_iter()
            .map(|document| document.update(cx, |document, cx| document.saved(cx)));
        let saves = future::join_all(saves.collect::<Vec<_>>());
        cx.spawn_in(window, async move |this, cx| {
            saves.await;
            this.update_in(cx, |this, window, cx| {
                let asks = Asks::Failed { gave_up_manual };
                if !this.asked_about(asks, cx).is_empty() {
                    this.ask_before_quitting(Quitting { leaving, asks }, window, cx);
                } else if gave_up_manual {
                    this.leave_past_files(leaving, window, cx);
                // Something may have been typed meanwhile.
                } else if this.may_leave(leaving, window, cx) {
                    this.leave(leaving, window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// The files that it `asks` about.
    fn asked_about(&self, asks: Asks, cx: &App) -> Vec<UnsavedWorktree> {
        let mut unsaved = self.projects.read(cx).every_unsaved_file(cx);
        match asks {
            Asks::Unsaved => unsaved.retain(|it| saves_by_hand(it, cx)),
            Asks::Failed { gave_up_manual } => {
                unsaved.retain(|it| !(gave_up_manual && saves_by_hand(it, cx)));
                for it in &mut unsaved {
                    it.files.retain(|file| file.read(cx).failed_to_save());
                }
                unsaved.retain(|it| !it.files.is_empty());
            }
            Asks::Comments | Asks::Copied(_) | Asks::Another => unsaved.clear(),
        }
        unsaved
    }

    pub(super) fn save_then_quit(
        &mut self,
        leaving: Leaving,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        PopoverHost::<Quitting>::close_popover(self, window, cx);
        let unsaved = self.projects.read(cx).every_unsaved_file(cx);
        self.save_and_leave(leaving, files(unsaved), false, window, cx);
    }

    fn quit_without_saving(
        &mut self,
        leaving: Leaving,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        PopoverHost::<Quitting>::close_popover(self, window, cx);
        let mut unsaved = self.projects.read(cx).every_unsaved_file(cx);
        unsaved.retain(|it| !saves_by_hand(it, cx));
        self.save_and_leave(leaving, files(unsaved), true, window, cx);
    }

    /// Names `worktree`: its project, and its folder too when it isn't the main one.
    fn place(&self, worktree: &Path, cx: &App) -> SharedString {
        let folder = name(worktree);
        let projects = self.projects.read(cx);
        let project = projects.project_at(worktree);
        match project.and_then(|id| projects.project(id)) {
            None => folder,
            Some(project) if project.repository.root == worktree => project.name.clone(),
            Some(project) => format!("{}, {folder}", project.name).into(),
        }
    }

    pub(super) fn quit_dialog(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (&asking, opened) = self.quitting.shown()?;
        let Quitting { leaving, asks } = asking;
        let dialog = match asks {
            Asks::Unsaved | Asks::Failed { .. } => self.files_dialog(asking, cx)?,
            Asks::Comments => self.comments_dialog(leaving, cx)?,
            Asks::Copied(unsent) => comments::copied_dialog(leaving, unsent, cx),
            Asks::Another => WarningDialog::new(
                "quit",
                "Close the other Tarkka too?",
                "",
                "Another Tarkka is open, and updating closes it without saving. To keep any \
                 unsaved edits in it, save them there first.",
                "Update anyway",
            )
            .on_confirm(view_callback(cx, |this: &mut Self, window, cx| {
                PopoverHost::<Quitting>::close_popover(this, window, cx);
                this.install_update_now(window, cx)
            })),
        };
        let dialog = dialog
            .cancel_keys(shortcut(&ClosePopover, cx))
            .on_cancel(popover::dismiss::<Quitting, _>(cx));
        let scope = self.scope();
        Some(popover::modal::<Quitting, _>(
            dialog, opened, scope, window, cx,
        ))
    }

    /// Asks about the files that would lose edits, unless none would by now.
    fn files_dialog(
        &self,
        Quitting { leaving, asks }: Quitting,
        cx: &mut Context<Self>,
    ) -> Option<WarningDialog> {
        let unsaved = self.asked_about(asks, cx);
        let shown = self.shown_worktree(cx).map(|(_, worktree)| worktree);
        let elsewhere = unsaved.iter().any(|it| Some(&*it.worktree) != shown);
        let places = unsaved.iter().map(|it| {
            let paths = it.files.iter().map(|file| file.read(cx).path().to_owned());
            (
                elsewhere.then(|| self.place(&it.worktree, cx)),
                paths.collect(),
            )
        });
        let files = UnsavedFiles::in_places(places.collect())?;

        let (act, acting) = (leaving.act(), leaving.acting());
        Some(match asks {
            Asks::Unsaved => files
                .ask_to_save("quit", acting, None)
                .on_confirm(view_callback(cx, move |this: &mut Self, window, cx| {
                    this.save_then_quit(leaving, window, cx)
                }))
                .on_discard(
                    "Don't save",
                    view_callback(cx, move |this: &mut Self, window, cx| {
                        this.quit_without_saving(leaving, window, cx)
                    }),
                ),
            _ => {
                let title = format!("{act} without saving {}?", files.which);
                let mut text = format!(
                    "{} edits couldn't be saved, and {acting} now loses them.",
                    files.their
                );
                // A write that failed says why in its own notice.
                let mut documents = unsaved.iter().flat_map(|it| &it.files);
                if documents.all(|file| file.read(cx).has_conflict()) {
                    text += match files.several() {
                        false => " The file changed on disk since it was opened.",
                        true => " The files changed on disk since they were opened.",
                    };
                }
                files
                    .dialog("quit", title, text, format!("{act} without saving"))
                    .on_confirm(view_callback(cx, move |this: &mut Self, window, cx| {
                        PopoverHost::<Quitting>::close_popover(this, window, cx);
                        this.leave_past_files(leaving, window, cx)
                    }))
            }
        })
    }
}

/// The last part of `path`.
fn name(path: &Path) -> SharedString {
    let name = path.file_name().unwrap_or(path.as_os_str());
    name.to_string_lossy().into_owned().into()
}

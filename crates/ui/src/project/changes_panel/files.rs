//! The rows of a list of changed files, flat or as a tree, and the path that shows
//! under the one the pointer rests on.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use components::{COPIED_FOR, DiffStat, ListRow, RingFill, StatusRing, Tone, Tooltip};
use gpui::{
    AnyElement, App, ClipboardItem, Context, ElementId, SharedString, Window, div, prelude::*,
};
use model::{FileChange, FileStatus, Joining, Staging};
use theme::{ActiveTheme, ColorRole, Typeset, dp};

use super::{ChangesEvent, ChangesPanel};
use crate::{
    changed_files::{Entry, FileLayout, Folder, Toggled, folder_row, outline},
    clear_after,
    project::{CopyPath, FileKey, Source},
    shortcut::shortcut,
    view_callback, view_callback_with,
};

/// Why a file that `joining` brought in stays staged.
pub(crate) fn part_of(joining: Joining) -> SharedString {
    format!("Part of the {}", joining.name()).into()
}

/// How long the pointer rests on a file before its path shows.
const TOOLTIP_DELAY: Duration = Duration::from_millis(500);

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum FileRow {
    File {
        index: usize,
        depth: usize,
        place: Option<SharedString>,
    },
    Folder {
        folder: Folder,
        open: bool,
    },
}

impl FileRow {
    /// Whether it's the row for `file`, or for a closed folder that has it.
    pub fn stands_for(&self, file: usize) -> bool {
        match self {
            FileRow::File { index, .. } => *index == file,
            FileRow::Folder { folder, open } => !open && folder.holds(Some(file)),
        }
    }
}

/// The rows of `files` that show while the one at `reading` is being read.
pub(super) fn file_rows(
    layout: FileLayout,
    files: &[FileChange],
    reading: Option<usize>,
    toggled: &Toggled,
) -> Vec<FileRow> {
    let entries = outline::entries(layout, files.iter().map(|file| file.path.as_path()));
    let is_open = |folder: &Folder| folder.is_open(reading, toggled);
    outline::shown(&entries, is_open)
        .into_iter()
        .map(|entry| match entries[entry].clone() {
            Entry::File {
                index,
                depth,
                place,
            } => FileRow::File {
                index,
                depth,
                place,
            },
            Entry::Folder(folder) => FileRow::Folder {
                open: is_open(&folder),
                folder,
            },
        })
        .collect()
}

impl ChangesPanel {
    /// A conflicted one that still has markers opens to be resolved instead, and so does one a
    /// merge or a rebase stopped on, settled or not. One that came in without a conflict stays
    /// staged.
    pub(in crate::project) fn toggle_staged(&mut self, path: &Path, cx: &mut Context<Self>) {
        let changes = self.worktree.changes(cx);
        if changes.stopped_on(path) {
            return cx.emit(ChangesEvent::ResolvePicked(Some(path.to_path_buf())));
        }
        let Some(file) = changes.file(path).filter(|file| !file.is_held()) else {
            return;
        };
        let staged = file.staging() != Staging::Staged;
        self.set_staged(path.to_path_buf(), staged, cx);
    }

    fn set_staged(&mut self, path: PathBuf, staged: bool, cx: &mut Context<Self>) {
        if self.worktree.changes(cx).file(&path).is_none() {
            return;
        }
        let again = path.clone();
        let trusted = self
            .worktree
            .trusted_or_ask(cx, move |this, _, cx| this.set_staged(again, staged, cx));
        if !trusted {
            return;
        }
        let worktree = self.worktree.path.clone();
        let left = self.worktree.projects.update(cx, |projects, cx| {
            projects.set_staged(&worktree, &path, staged, cx)
        });
        cx.spawn(async move |this, cx| {
            if !left.await.is_empty() {
                this.update(cx, |_, cx| cx.emit(ChangesEvent::MarkersLeft(path)))
                    .ok();
            }
        })
        .detach();
    }

    /// Needed when the panel is hidden, where no row hears the pointer leave.
    pub(in crate::project) fn forget_hover(&mut self, cx: &mut Context<Self>) {
        self.hovered = None;
        self.tooltip = None;
        self.tooltip_delay = None;
        self.copied = None;
        cx.notify();
    }

    fn hover(&mut self, key: FileKey, hovered: bool, cx: &mut Context<Self>) {
        if !hovered {
            if self.hovered.as_ref() == Some(&key) {
                self.forget_hover(cx);
            }
            return;
        }
        // The new row can report hover before the old one reports leaving, so the old row's
        // path must go now, or Ctrl Shift C would copy it.
        if self.tooltip.as_ref().is_some_and(|tooltip| *tooltip != key) {
            self.tooltip = None;
            self.copied = None;
            cx.notify();
        }
        self.hovered = Some(key.clone());
        self.tooltip_delay = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(TOOLTIP_DELAY).await;
            this.update(cx, |this, cx| {
                if this.hovered.as_ref() == Some(&key) {
                    this.tooltip = Some(key);
                    cx.notify();
                }
            })
            .ok();
        }));
    }

    /// Returns whether a path showed.
    pub(crate) fn copy_path(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(file) = (self.tooltip.as_ref()).and_then(|key| self.worktree.file(key, cx)) else {
            return false;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(file.path.display().to_string()));
        self.copied = Some(clear_after(COPIED_FOR, |this| this.copied = None, cx));
        cx.notify();
        true
    }

    pub(super) fn render_file_row(
        &self,
        source: &Source,
        files: &[FileChange],
        row: &FileRow,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match row {
            FileRow::Folder { folder, open } => {
                let key = FileKey {
                    source: source.clone(),
                    path: folder.path.clone(),
                };
                let reading = index_in(source, files, self.selected.as_ref());
                let (open, toggled) = (*open, folder.path.clone());
                let source = source.clone();
                folder_row(element_id("folder", &key), folder, open, cx)
                    .selected(!open && folder.holds(reading))
                    .on_click(view_callback_with(
                        cx,
                        move |this: &mut Self, _: usize, _, cx| {
                            let folders = this.toggled.entry(source.clone()).or_default();
                            folders.insert(toggled.clone(), !open);
                            cx.notify()
                        },
                    ))
                    .into_any_element()
            }
            FileRow::File {
                index,
                depth,
                place,
            } => {
                let Some(file) = files.get(*index) else {
                    return div().into_any_element();
                };
                let key = file_key(source, file);
                self.file_row(key, file, cx)
                    .depth(*depth)
                    .when_some(place.clone(), ListRow::detail)
                    .into_any_element()
            }
        }
    }

    fn file_row(&self, key: FileKey, file: &FileChange, cx: &mut Context<Self>) -> ListRow {
        let uncommitted = key.source == Source::Uncommitted;
        let fill = match uncommitted {
            true => ring_fill(file.staging()),
            false => RingFill::Full,
        };
        let ring = StatusRing::new(element_id("ring", &key), fill)
            .color(status_color(file.status()))
            .locked(file.is_held());
        let ring = if uncommitted {
            let path = key.path.clone();
            ring.on_click(view_callback(cx, move |this: &mut Self, _, cx| {
                this.toggle_staged(&path, cx)
            }))
        } else {
            ring.size(dp(10.))
        };
        let selected = self.selected.as_ref() == Some(&key);
        let menu_open = uncommitted && self.file_menu_on(&key.path);
        let row = ListRow::new(element_id("file", &key), file.name())
            .narrow()
            .leading(ring)
            .when(fill == RingFill::Checked, ListRow::muted)
            .map(|row| match file.is_conflicted() {
                true => row.trailing(
                    div()
                        .typeset(cx.density().small)
                        .text_color(cx.theme().colors.diff_removed)
                        .child("Conflict"),
                ),
                false => row.trailing(DiffStat::new(file.added, file.removed)),
            })
            .selected(selected)
            .hovered(menu_open || self.hovered.as_ref() == Some(&key))
            .when(uncommitted, |row| {
                let path = key.path.clone();
                row.on_secondary_click(view_callback_with(
                    cx,
                    move |this: &mut Self, position, window, cx| {
                        this.open_file_menu(path.clone(), position, window, cx)
                    },
                ))
            })
            .on_click(view_callback_with(cx, {
                let key = key.clone();
                move |_: &mut Self, _: usize, _: &mut Window, cx: &mut Context<Self>| {
                    let key = key.clone();
                    cx.emit(ChangesEvent::Picked(key))
                }
            }))
            .on_hover(view_callback_with(cx, {
                let key = key.clone();
                move |this: &mut Self, hovered: bool, _: &mut Window, cx: &mut Context<Self>| {
                    this.hover(key.clone(), hovered, cx)
                }
            }));
        if self.tooltip.as_ref() != Some(&key) {
            row
        } else if self.copied.is_some() {
            let says = div()
                .debug_selector(|| "copied-path".into())
                .child("Copied path");
            row.below(Tooltip::new(says).tone(Tone::Success))
        } else {
            let copy = shortcut(&CopyPath, cx);
            let held = file.merged_in.filter(|_| file.is_held());
            row.below(
                Tooltip::new(path_label(file, cx))
                    .when_some(held, |it, joining| it.detail(part_of(joining)))
                    .when_some(copy, |tooltip, keys| tooltip.shortcut("Copy", keys)),
            )
        }
    }
}

/// Where the file that `key` names is among `files`, which are the ones in `source`.
pub(super) fn index_in(
    source: &Source,
    files: &[FileChange],
    key: Option<&FileKey>,
) -> Option<usize> {
    let key = key.filter(|key| key.source == *source)?;
    files.iter().position(|file| file.path == key.path)
}

pub(super) fn ring_fill(staging: Staging) -> RingFill {
    match staging {
        Staging::Unstaged => RingFill::Empty,
        Staging::Partly => RingFill::Half,
        Staging::Staged => RingFill::Checked,
    }
}

pub(in crate::project) fn status_color(status: FileStatus) -> ColorRole {
    match status {
        FileStatus::Added | FileStatus::Untracked => |colors| colors.diff_added,
        FileStatus::Modified | FileStatus::Renamed => |colors| colors.diff_modified,
        FileStatus::Deleted | FileStatus::Conflicted => |colors| colors.diff_removed,
    }
}

fn path_label(file: &FileChange, cx: &App) -> impl IntoElement {
    let theme = cx.theme();
    let folder = file.folder();
    div()
        .flex()
        .font_family(theme.fonts.code.clone())
        .when(!folder.is_empty(), |label| {
            label.child(
                div()
                    .text_color(theme.colors.text_faint)
                    .child(format!("{folder}/")),
            )
        })
        .child(
            div()
                .text_color(theme.colors.text_strong)
                .child(file.name()),
        )
}

fn file_key(source: &Source, file: &FileChange) -> FileKey {
    FileKey {
        source: source.clone(),
        path: file.path.clone(),
    }
}

fn element_name(key: &FileKey) -> String {
    let path = key.path.display();
    match &key.source {
        Source::Uncommitted => format!("uncommitted-{path}"),
        Source::Commit(sha) => format!("{sha}-{path}"),
    }
}

fn element_id(kind: &str, key: &FileKey) -> ElementId {
    ElementId::Name(format!("{}-{kind}", element_name(key)).into())
}

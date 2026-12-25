//! The rows of a list of changed files, as a list, a tree or by symbol, and the path that shows
//! under the one the pointer rests on.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use components::{
    COPIED_FOR, DiffStat, Icon, IconName, ListRow, RingFill, StatusRing, Tone, Tooltip,
};
use gpui::{
    AnyElement, App, ClipboardItem, Context, ElementId, SharedString, Window, div, prelude::*,
};
use model::{FileChange, FileStatus, Joining, Staging, SymbolKind};
use theme::{ActiveTheme, ColorRole, IconSize};

use super::{ChangesEvent, ChangesPanel};
use crate::{
    clear_after,
    project::{CopyPath, FileKey, FileLayout, Source},
    shortcut::shortcut,
    tree::{Entry, Open, RowKind, Shape, rows},
    view_callback, view_callback_with,
};

/// Why a file that `joining` brought in stays staged.
pub(crate) fn part_of(joining: Joining) -> SharedString {
    format!("Part of the {}", joining.name()).into()
}

/// How long the pointer rests on a file before its path shows.
const TOOLTIP_DELAY: Duration = Duration::from_millis(500);

/// One row of a list of changed files in the current layout.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum FileRow {
    /// The file at this index of the list, `depth` folders in.
    File { index: usize, depth: usize },
    /// A folder of the tree layout, at `position` among its rows.
    Folder {
        name: String,
        depth: usize,
        position: usize,
    },
    /// A symbol of the file at index `file`.
    Symbol { file: usize, symbol: usize },
}

/// The rows `files` from `source` lay out as in `layout`, with the symbols of files in `folded`
/// hidden.
pub(super) fn file_rows(
    layout: FileLayout,
    folded: &[FileKey],
    source: &Source,
    files: &[FileChange],
) -> Vec<FileRow> {
    match layout {
        FileLayout::List => (0..files.len())
            .map(|index| FileRow::File { index, depth: 0 })
            .collect(),
        FileLayout::Tree => {
            let shape = Shape {
                open: Open::All,
                fold: true,
                sort: None,
            };
            rows(files.iter().map(|file| Entry::file(&file.path)), &shape)
                .into_iter()
                .enumerate()
                .map(|(position, row)| match row.kind {
                    RowKind::Folder { .. } => FileRow::Folder {
                        name: row.name,
                        depth: row.depth,
                        position,
                    },
                    RowKind::File { index } => FileRow::File {
                        index,
                        depth: row.depth,
                    },
                })
                .collect()
        }
        FileLayout::Symbols => {
            let mut rows = Vec::new();
            for (index, file) in files.iter().enumerate() {
                rows.push(FileRow::File { index, depth: 0 });
                if !folded.contains(&file_key(source, file)) {
                    rows.extend((0..file.symbols.len()).map(|symbol| FileRow::Symbol {
                        file: index,
                        symbol,
                    }));
                }
            }
            rows
        }
    }
}

impl ChangesPanel {
    /// Stages all of the file at `path`, or unstages it once it's fully staged. A conflicted one
    /// that still has markers opens to be resolved instead, and so does one a merge or a rebase
    /// stopped on, settled or not. One that came in without a conflict stays staged.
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

    /// Forgets the row the pointer rests on, with its path, as when the pointer leaves it or the
    /// panel is hidden, where no row hears the pointer leave.
    pub(in crate::project) fn forget_hover(&mut self, cx: &mut Context<Self>) {
        self.hovered = None;
        self.tooltip = None;
        self.tooltip_delay = None;
        self.copied = None;
        cx.notify();
    }

    /// Starts the delay before the path shows, or hides it when the pointer leaves.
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

    /// Copies the path that shows, as Ctrl Shift C does, and says whether one showed.
    pub(crate) fn copy_path(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(file) = (self.tooltip.as_ref()).and_then(|key| self.worktree.file(key, cx)) else {
            return false;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(file.path.display().to_string()));
        self.copied = Some(clear_after(COPIED_FOR, |this| this.copied = None, cx));
        cx.notify();
        true
    }

    /// Draws `row` of the list `files` from `source`.
    pub(super) fn render_file_row(
        &self,
        source: &Source,
        files: &[FileChange],
        row: &FileRow,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match row {
            FileRow::Folder {
                name,
                depth,
                position,
            } => ListRow::new(("folder", *position), name.clone())
                .depth(*depth)
                .disclosure(true)
                .muted()
                .into_any_element(),
            FileRow::File { index, depth } => {
                let Some(file) = files.get(*index) else {
                    return div().into_any_element();
                };
                let key = file_key(source, file);
                let row = self.file_row(key.clone(), file, *depth, cx);
                if self.layout != FileLayout::Symbols {
                    return row.into_any_element();
                }
                let open = !self.is_folded(&key);
                let toggle = view_callback(
                    cx,
                    move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
                        this.toggle_folded(key.clone());
                        cx.notify()
                    },
                );
                row.disclosure(open)
                    .on_disclosure(toggle)
                    .into_any_element()
            }
            FileRow::Symbol { file, symbol } => match files.get(*file) {
                Some(file_change) if *symbol < file_change.symbols.len() => {
                    self.symbol_row(&file_key(source, file_change), file_change, *symbol, cx)
                }
                _ => div().into_any_element(),
            },
        }
    }

    fn file_row(
        &self,
        key: FileKey,
        file: &FileChange,
        depth: usize,
        cx: &mut Context<Self>,
    ) -> ListRow {
        let fill = match file.staging() {
            Staging::Unstaged => RingFill::Empty,
            Staging::Partly => RingFill::Half,
            Staging::Staged => RingFill::Full,
        };
        let ring =
            StatusRing::new(element_id("ring", &key), fill).color(status_color(file.status()));
        let ring = ring.locked(file.is_held());
        let ring = if key.source == Source::Uncommitted {
            let path = key.path.clone();
            ring.on_click(view_callback(cx, move |this: &mut Self, _, cx| {
                this.toggle_staged(&path, cx)
            }))
        } else {
            ring
        };
        let selected = self.selected.as_ref() == Some(&key) && self.selected_symbol.is_none();
        let uncommitted = key.source == Source::Uncommitted;
        let menu_open = uncommitted && self.file_menu_on(&key.path);
        let row = ListRow::new(element_id("file", &key), file.name())
            .depth(depth)
            .leading(ring)
            .trailing(DiffStat::new(file.added, file.removed))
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
                    cx.emit(ChangesEvent::Picked { key, symbol: None })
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

    fn symbol_row(
        &self,
        key: &FileKey,
        file: &FileChange,
        index: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let symbol = &file.symbols[index];
        let icon = match symbol.kind {
            SymbolKind::Function => IconName::Braces,
            SymbolKind::Type => IconName::Box,
            SymbolKind::Heading => IconName::Hash,
        };
        let selected = self.selected.as_ref() == Some(key) && self.selected_symbol == Some(index);
        ListRow::new(
            ElementId::Name(format!("{}-symbol-{index}", element_name(key)).into()),
            symbol.name.clone(),
        )
        // One step in, past the file's arrow, so the symbol's icon lines up under the file's ring.
        .depth(1)
        .compact()
        .muted()
        .when(symbol.kind != SymbolKind::Heading, ListRow::code)
        .leading(
            Icon::new(icon)
                .size(IconSize::Small)
                .color(cx.theme().colors.text_faint),
        )
        .trailing(DiffStat::new(symbol.added, symbol.removed))
        .selected(selected)
        .on_click(view_callback_with(cx, {
            let key = key.clone();
            move |_: &mut Self, _: usize, _: &mut Window, cx: &mut Context<Self>| {
                let key = key.clone();
                cx.emit(ChangesEvent::Picked {
                    key,
                    symbol: Some(index),
                })
            }
        }))
        .into_any_element()
    }
}

/// New files are green, changed or moved ones amber, and deleted or conflicted ones red.
fn status_color(status: FileStatus) -> ColorRole {
    match status {
        FileStatus::Added | FileStatus::Untracked => |colors| colors.diff_added,
        FileStatus::Modified | FileStatus::Renamed => |colors| colors.diff_modified,
        FileStatus::Deleted | FileStatus::Conflicted => |colors| colors.diff_removed,
    }
}

/// The file's folder in faint text, then its name.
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

//! Settling a merge's conflicts from the main view's header: how many the selected file has
//! left, the steps between them and on to the next conflicted file, and marking a file resolved.
//! A file one side deleted is settled in `deleted_side`.

use std::path::{Path, PathBuf};

use components::{
    Button, ButtonStyle, ConfirmButton, ConfirmState, IconButton, IconName, SegmentedControl,
};
use gpui::{Action, AnyElement, App, Context, div, prelude::*};
use model::{
    ConflictedFile, Document, DocumentEvent, FileChange, FileKey, Source, conflicts, stray_markers,
};
use theme::{ActiveTheme, dp};

use super::{MainView, tabs::TabId};
use crate::{
    editor::{CONFLICT_LAYOUT, ConflictLayout, ConflictStep, NextConflict, PreviousConflict},
    shortcut::shortcut,
    view_callback, view_callback_with,
};

impl MainView {
    /// What the header says about conflicts beside the selected file's path. A conflicted file
    /// counts the ones it has left, or the markers left behind, beside arrows that step through
    /// them. Once it has no conflicts it offers to mark it resolved, which asks first when markers
    /// are left. Any other uncommitted file leads to the next conflicted one.
    pub(in crate::project) fn render_conflict_controls(
        &self,
        key: &FileKey,
        file: &FileChange,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let colors = &cx.theme().colors;
        if !file.is_conflicted() {
            let next = self.conflicted_file(&key.path, ConflictStep::Next, cx)?;
            let name = next.file_name()?.to_string_lossy().into_owned();
            let button = Button::new("next-conflicted", format!("Next: {name}"))
                .icon(IconName::ArrowDown)
                .small()
                .on_click(view_callback(cx, move |this: &mut Self, _, cx| {
                    this.select_uncommitted_path(&next, cx)
                }));
            return (key.source == Source::Uncommitted).then(|| button.into_any_element());
        }
        let editor = self.half.editor.read(cx);
        let document = editor.document()?.read(cx);
        if document.key() != key {
            return None;
        }
        let left = editor.conflict_count();
        if let Some(side) = editor.deleted_side(cx).filter(|_| left == 0) {
            return Some(self.render_deleted_side(side, cx));
        }
        // Until its sides are read, a file with no conflicts may be one a side deleted.
        if left == 0 && self.reading_conflict_sides() {
            return None;
        }
        let markers = editor.stray_marker_count();
        let count = |selector: String, count: usize, one: &str, many: &str| {
            let said = match count {
                1 => format!("1 {one}"),
                count => format!("{count} {many}"),
            };
            div()
                .debug_selector(|| selector)
                .text_color(colors.diff_modified)
                .child(said)
        };
        let controls = div().flex().flex_none().items_center().gap_2();
        let controls = match (left, markers) {
            (0, 0) => controls.child("No conflicts left").child(
                Button::new("mark-resolved", "Mark resolved")
                    .icon(IconName::Check)
                    .style(ButtonStyle::Outline)
                    .small()
                    .on_click(view_callback(cx, |this: &mut Self, _, cx| {
                        this.resolve(false, cx)
                    })),
            ),
            (0, _) => controls
                .child(count(
                    format!("markers-left:{markers}"),
                    markers,
                    "marker left",
                    "markers left",
                ))
                .child(Self::render_conflict_steps("marker", cx))
                .child(self.render_resolve_anyway(markers, cx)),
            _ => controls
                .child(count(
                    format!("conflicts-left:{left}"),
                    left,
                    "conflict",
                    "conflicts",
                ))
                .child(Self::render_conflict_steps("conflict", cx)),
        };
        Some(controls.into_any_element())
    }

    /// The arrows that step through the file's conflicts or markers, as `what` names them.
    fn render_conflict_steps(what: &str, cx: &mut Context<Self>) -> impl IntoElement {
        let step = |id, icon, name: String, action: &dyn Action, step| {
            let tooltip = match shortcut(action, cx) {
                Some(keys) => format!("{name} ({keys})"),
                None => name,
            };
            IconButton::new(id, icon)
                .tooltip(tooltip)
                .on_click(view_callback(cx, move |this: &mut Self, _, cx| {
                    this.half
                        .editor
                        .update(cx, |editor, cx| editor.step_conflict(step, cx))
                }))
        };
        div()
            .flex()
            .child(step(
                "previous-conflict",
                IconName::ArrowUp,
                format!("Previous {what}"),
                &PreviousConflict,
                ConflictStep::Previous,
            ))
            // The arrows are one control, so they sit closer than two buttons.
            .child(div().ml(-dp(6.)).child(step(
                "next-conflict",
                IconName::ArrowDown,
                format!("Next {what}"),
                &NextConflict,
                ConflictStep::Next,
            )))
    }

    /// Mark resolved for a file with stray `markers`, which may be lines of its own, so it asks
    /// before leaving them in.
    fn render_resolve_anyway(&self, markers: usize, cx: &mut Context<Self>) -> impl IntoElement {
        // An edit that changes how many there are takes the question back.
        let state = match self.half.leaving_markers == Some(markers) {
            true => ConfirmState::Armed,
            false => ConfirmState::Idle,
        };
        ConfirmButton::new("resolve-anyway", IconName::Check, "Mark resolved anyway?")
            .label("Mark resolved")
            .icon_color(|colors| colors.text)
            .bordered()
            .state(state)
            .on_arm(view_callback(cx, move |this: &mut Self, _, cx| {
                this.half.leaving_markers = Some(markers);
                cx.notify();
            }))
            .on_confirm(view_callback(cx, |this: &mut Self, _, cx| {
                this.half.leaving_markers = None;
                this.resolve(false, cx)
            }))
            .on_disarm(view_callback(cx, |this: &mut Self, _, cx| {
                this.disarm(cx);
            }))
    }

    /// Takes back the question Mark resolved or Delete asks. Says whether one was asking.
    pub(in crate::project) fn disarm(&mut self, cx: &mut Context<Self>) -> bool {
        if self.half.leaving_markers.take().is_none() {
            return self.disarm_delete(cx);
        }
        cx.notify();
        true
    }

    /// Reads the selected file's sides for the editor to show, once for as long as it's the
    /// conflicted file that shows. Otherwise the editor has none.
    pub(in crate::project) fn read_conflict_sides(&mut self, wanted: bool, cx: &mut Context<Self>) {
        let wanted = self.selected().cloned().filter(|_| wanted);
        if self.half.conflict_sides.as_ref().map(|(key, _)| key) == wanted.as_ref() {
            return;
        }
        self.half.conflict_sides = wanted.map(|key| {
            let read = self.worktree.projects.update(cx, |projects, cx| {
                projects.open_conflict_sides(&self.worktree.path, &key.path, cx)
            });
            let of = key.clone();
            let read = cx.spawn(async move |this, cx| {
                // A failure is reported, and the conflicts show inline without the sides.
                let sides = read.await.ok().and_then(ConflictedFile::documents);
                this.update(cx, |this, cx| {
                    this.in_half_with(&TabId::File(of.clone()), |this| {
                        if this.selected() == Some(&of) {
                            this.half
                                .editor
                                .update(cx, |editor, cx| editor.set_conflict_sides(sides, cx));
                        }
                        this.half.conflict_sides_read = Some(of);
                    });
                    cx.notify();
                })
                .ok();
            });
            (key, read)
        });
        if self.half.conflict_sides.is_none() {
            self.half
                .editor
                .update(cx, |editor, cx| editor.set_conflict_sides(None, cx));
        }
    }

    /// Whether the selected file's sides are being read.
    fn reading_conflict_sides(&self) -> bool {
        let reading = self.half.conflict_sides.as_ref().map(|(key, _)| key);
        reading.is_some() && reading != self.half.conflict_sides_read.as_ref()
    }

    /// The switch between the three panes and the inline layout, for a conflicted file whose
    /// sides are read.
    pub(in crate::project) fn render_conflict_layout(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        const LAYOUTS: [(ConflictLayout, IconName, &str); 2] = [
            (ConflictLayout::Inline, IconName::Rows3, "Inline"),
            (ConflictLayout::Panes, IconName::Columns3, "Three panes"),
        ];
        if !self.half.editor.read(cx).has_conflict_sides() {
            return None;
        }
        let layout = CONFLICT_LAYOUT.get_in(self.worktree.scope(), cx);
        let selected = LAYOUTS.iter().position(|(each, ..)| *each == layout);
        let icons = LAYOUTS.iter().map(|(_, icon, _)| *icon);
        let switch = SegmentedControl::icons("conflict-layout", icons, selected)
            .tooltips(LAYOUTS.iter().map(|(.., name)| *name))
            .on_select(view_callback_with(
                cx,
                |this: &mut Self, index: usize, _, cx| {
                    CONFLICT_LAYOUT.set(LAYOUTS[index].0, cx);
                    this.half
                        .editor
                        .update(cx, |editor, cx| editor.conflict_layout_changed(cx));
                },
            ));
        Some(switch.into_any_element())
    }

    /// The conflicted file a step from the one at `path` gets to, going round the uncommitted
    /// files. None when no other file is conflicted.
    pub(in crate::project) fn conflicted_file(
        &self,
        path: &Path,
        step: ConflictStep,
        cx: &App,
    ) -> Option<PathBuf> {
        let changes = self.worktree.changes(cx);
        let files = &changes.uncommitted;
        let count = files.len();
        let from = files.iter().position(|file| file.path == path);
        (0..count)
            .map(|nth| match step {
                ConflictStep::Next => (from.map_or(0, |from| from + 1) + nth) % count,
                ConflictStep::Previous => (from.unwrap_or(0) + count - 1 - nth) % count,
            })
            .filter(|&index| Some(index) != from)
            .find(|&index| files[index].is_conflicted())
            .map(|index| files[index].path.clone())
    }

    /// Goes on from the selected file's last conflict in the way of `step`: into the next
    /// conflicted file, or round to this file's other end when it's the only one.
    pub(in crate::project) fn leave_conflicts(
        &mut self,
        step: ConflictStep,
        cx: &mut Context<Self>,
    ) {
        let Some(selected) = self.selected().cloned() else {
            return;
        };
        match self.conflicted_file(&selected.path, step, cx) {
            Some(path) => self.open_conflicts(path, step, cx),
            None => self
                .half
                .editor
                .update(cx, |editor, cx| editor.enter_conflicts(step, cx)),
        }
    }

    /// Shows the uncommitted file at `path` at its first conflict, or its last when stepping back.
    pub(in crate::project) fn open_conflicts(
        &mut self,
        path: PathBuf,
        step: ConflictStep,
        cx: &mut Context<Self>,
    ) {
        let key = FileKey {
            source: Source::Uncommitted,
            path,
        };
        self.half.entering_conflicts = Some((key.clone(), step));
        self.select(key, None, cx);
    }

    pub(in crate::project) fn select_uncommitted_path(
        &mut self,
        path: &Path,
        cx: &mut Context<Self>,
    ) {
        let key = FileKey {
            source: Source::Uncommitted,
            path: path.to_path_buf(),
        };
        self.select(key, None, cx);
    }

    /// Saves the selected file and stages it, which is how Git records its conflicts as settled.
    /// With `go_on`, then shows the next conflicted file. Does nothing while the file has conflicts
    /// left. The caller has asked about any stray markers.
    pub(in crate::project) fn resolve(&mut self, go_on: bool, cx: &mut Context<Self>) {
        let (Some(key), Some(document)) = (
            self.selected().cloned(),
            self.half.editor.read(cx).document().cloned(),
        ) else {
            return;
        };
        let markers = |document: &Document| stray_markers(document.text()).len();
        let agreed = markers(document.read(cx));
        let settled = move |document: &Document| {
            conflicts(document.text()).is_empty() && markers(document) <= agreed
        };
        if !settled(document.read(cx)) {
            return;
        }
        let trusted = self
            .worktree
            .trusted_or_ask(cx, move |this, _, cx| this.resolve(go_on, cx));
        if !trusted {
            return;
        }
        let next = go_on
            .then(|| self.conflicted_file(&key.path, ConflictStep::Next, cx))
            .flatten();
        let stage = move |this: &mut Self, cx: &mut Context<Self>| {
            this.stage(&key.path, cx);
            if let Some(next) = &next {
                this.select_uncommitted_path(next, cx);
            }
        };
        if !document.read(cx).is_dirty() {
            return stage(self, cx);
        }
        // Git stages the file as it is on disk, so the edits go there first.
        self.half.resolving = Some(cx.subscribe(&document, move |this, document, event, cx| {
            if matches!(event, DocumentEvent::Saved) {
                this.half.resolving = None;
                // If this save fails, the next one to go through may have conflicts again.
                if settled(document.read(cx)) {
                    stage(this, cx);
                }
            }
        }));
        document.update(cx, |document, cx| document.save(cx));
    }

    fn stage(&mut self, path: &Path, cx: &mut Context<Self>) {
        let worktree = self.worktree.path.clone();
        self.worktree.projects.update(cx, |projects, cx| {
            projects.mark_resolved(&worktree, path, cx)
        });
    }
}

#[cfg(test)]
mod tests;

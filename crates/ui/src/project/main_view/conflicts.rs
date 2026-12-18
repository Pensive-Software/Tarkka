//! Settling a merge's conflicts from the main view's header: how many the selected file has
//! left, the steps between them and on to the next conflicted file, and marking a file resolved.
//! A file one side deleted is settled in `deleted_side`.

use std::path::{Path, PathBuf};

use components::{Button, ButtonStyle, IconButton, IconName, SegmentedControl};
use gpui::{Action, AnyElement, App, Context, div, prelude::*};
use model::{DocumentEvent, FileChange, FileKey, Source};
use theme::{ActiveTheme, dp};

use super::{MainView, tabs::TabId};
use crate::{
    editor::{CONFLICT_LAYOUT, ConflictLayout, ConflictStep, NextConflict, PreviousConflict},
    shortcut::shortcut,
    view_callback, view_callback_with,
};

impl MainView {
    /// What the header says about conflicts beside the selected file's path. A conflicted file
    /// counts the ones it has left, between arrows that step through them, and once it has none
    /// offers to mark it resolved. Any other uncommitted file leads to the next conflicted one.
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
        if let Some(side) = editor.deleted_side(cx) {
            return Some(self.render_deleted_side(side, cx));
        }
        let controls = div().flex().flex_none().items_center().gap_2();
        let controls = match editor.conflict_count() {
            // Until its sides are read, a file with no conflicts may be one a side deleted.
            0 if self.reading_conflict_sides() => return None,
            0 => controls.child("No conflicts left").child(
                Button::new("mark-resolved", "Mark resolved")
                    .icon(IconName::Check)
                    .style(ButtonStyle::Outline)
                    .small()
                    .on_click(view_callback(cx, |this: &mut Self, _, cx| {
                        this.resolve(false, cx)
                    })),
            ),
            left => {
                let step = |id, icon, name: &str, action: &dyn Action, step| {
                    let tooltip = match shortcut(action, cx) {
                        Some(keys) => format!("{name} ({keys})"),
                        None => name.to_owned(),
                    };
                    IconButton::new(id, icon)
                        .tooltip(tooltip)
                        .on_click(view_callback(cx, move |this: &mut Self, _, cx| {
                            this.half
                                .editor
                                .update(cx, |editor, cx| editor.step_conflict(step, cx))
                        }))
                };
                let (previous, next) = (ConflictStep::Previous, ConflictStep::Next);
                controls
                    .child(
                        div()
                            .debug_selector(move || format!("conflicts-left:{left}"))
                            .text_color(colors.diff_modified)
                            .child(match left {
                                1 => "1 conflict".to_owned(),
                                left => format!("{left} conflicts"),
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .child(step(
                                "previous-conflict",
                                IconName::ArrowUp,
                                "Previous conflict",
                                &PreviousConflict,
                                previous,
                            ))
                            // The arrows are one control, so they sit closer than two buttons.
                            .child(div().ml(-dp(6.)).child(step(
                                "next-conflict",
                                IconName::ArrowDown,
                                "Next conflict",
                                &NextConflict,
                                next,
                            ))),
                    )
            }
        };
        Some(controls.into_any_element())
    }

    /// Reads the selected file's two sides for the editor's three panes, once for as long as
    /// it's the conflicted file that shows. Otherwise the editor has none.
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
                let sides = read.await.ok().flatten();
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
            Some(path) => {
                let key = FileKey {
                    source: Source::Uncommitted,
                    path,
                };
                self.half.entering_conflicts = Some((key.clone(), step));
                self.select(key, None, cx);
            }
            None => self
                .half
                .editor
                .update(cx, |editor, cx| editor.enter_conflicts(step, cx)),
        }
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

    /// Settles the selected file's conflicts once it's open, as clicking through them does, and
    /// then marks it resolved if `mark` is set.
    #[cfg(feature = "mocks")]
    pub fn settle_when_open(&mut self, mark: bool, cx: &mut Context<Self>) {
        let mut settled = false;
        cx.observe(&self.half.editor, move |this, editor, cx| {
            if !settled && editor.read(cx).conflict_count() > 0 {
                settled = true;
                editor.update(cx, |editor, cx| editor.settle_conflicts(cx));
                if mark {
                    this.resolve(false, cx);
                }
            }
        })
        .detach();
    }

    /// Saves the selected file and stages it, which is how Git records its conflicts as settled.
    /// With `go_on`, then shows the next conflicted file.
    pub(in crate::project) fn resolve(&mut self, go_on: bool, cx: &mut Context<Self>) {
        let (Some(key), Some(document)) = (
            self.selected().cloned(),
            self.half.editor.read(cx).document().cloned(),
        ) else {
            return;
        };
        if !self.worktree.trusted_or_ask(cx) {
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
        self.half.resolving = Some(cx.subscribe(&document, move |this, _, event, cx| {
            if matches!(event, DocumentEvent::Saved) {
                this.half.resolving = None;
                stage(this, cx);
            }
        }));
        document.update(cx, |document, cx| document.save(cx));
    }

    fn stage(&mut self, path: &Path, cx: &mut Context<Self>) {
        let worktree = self.worktree.path.clone();
        self.worktree.projects.update(cx, |projects, cx| {
            projects.set_staged(&worktree, path, true, cx)
        });
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;
    use model::fixtures::{CONFLICTED_SAMPLE, FakeGit, HARBOR_ROOT};

    use super::*;
    use crate::{test_support::allow_whole_window, text_editing::TextEditing as _};

    /// The other file the sample merge left a conflict in, which sorts first.
    const OTHER: &str = "src/gui/layout.rs";

    /// Stays inline: the cursor is drawn only in a focused editor, and picking a file by its row
    /// leaves the focus outside the editor, so no flow sees where coming back landed.
    #[gpui::test]
    async fn picking_another_file_before_a_step_arrives_drops_the_step(cx: &mut TestAppContext) {
        allow_whole_window();
        cx.update(|cx| CONFLICT_LAYOUT.set(ConflictLayout::Inline, cx));
        let (view, _, _, cx) =
            crate::test_support::project_window_on(FakeGit::default(), HARBOR_ROOT, cx).await;
        let main_view = view.read_with(cx, |view, _| view.main_view().clone());
        main_view.update(cx, |main_view, cx| {
            main_view.half.editor.update(cx, |editor, cx| {
                editor.step_conflict(ConflictStep::Previous, cx);
            });
        });
        main_view.update(cx, |main_view, cx| {
            main_view.select_uncommitted_path(Path::new(OTHER), cx)
        });
        cx.run_until_parked();
        // Coming back to the file by hand lands on its first change, not the step's last conflict.
        main_view.update(cx, |main_view, cx| {
            main_view.select_uncommitted_path(Path::new(CONFLICTED_SAMPLE), cx);
        });
        cx.run_until_parked();
        let (left, line) = main_view.read_with(cx, |main_view, cx| {
            let editor = main_view.half.editor.read(cx);
            let text = editor.document().unwrap().read(cx).text();
            (
                editor.conflict_count(),
                text.byte_to_line(editor.selection().cursor()),
            )
        });
        assert_eq!(
            main_view.read_with(cx, |main_view, _| main_view
                .selected()
                .cloned()
                .unwrap()
                .path),
            Path::new(CONFLICTED_SAMPLE)
        );
        assert_eq!((left, line), (2, 2));
    }
}

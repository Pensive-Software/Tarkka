//! A conflicted file that one side deleted and the other kept: which side deleted it and where,
//! the line its empty pane shows, and whether deleting the file too would lose work Git has no
//! copy of.

use components::DiffRow;
use gpui::{AnyElement, App, SharedString, div, prelude::*};
use model::ConflictSide;
use theme::{ActiveTheme, Typeset};

use super::Editor;

impl Editor {
    /// The side that deleted the conflicted file, once its sides are read, when the other kept it.
    pub fn deleted_side(&self, cx: &App) -> Option<ConflictSide> {
        self.conflicts
            .conflicted()
            .then(|| self.panes.deleted_side(cx))
            .flatten()
    }

    /// Where `side` deleted the file, such as "Deleted on master": a branch's name, a commit's
    /// short SHA, or the side's own name when Git isn't partway through anything.
    pub fn deleted_on(&self, side: ConflictSide) -> SharedString {
        let name = match side {
            ConflictSide::Ours => "ours",
            _ => "theirs",
        };
        let place = self.panes.place(side).map_or(name, |place| place.as_ref());
        format!("Deleted on {place}").into()
    }

    /// Whether deleting the file would lose work Git has no copy of: edits that aren't saved,
    /// or a file on disk other than the side that kept it.
    pub fn deleting_loses_work(&self, cx: &App) -> bool {
        let Some(document) = self.document.as_ref().map(|document| document.read(cx)) else {
            return false;
        };
        let kept = match self.deleted_side(cx) {
            Some(ConflictSide::Ours) => self.panes.side_text(ConflictSide::Theirs, cx),
            Some(_) => self.panes.side_text(ConflictSide::Ours, cx),
            None => return false,
        };
        document.is_dirty() || kept != Some(document.text())
    }

    /// What the deleted side shows inline in place of lines, and what accepting it does.
    pub(super) fn render_deleting(&self, cx: &App) -> AnyElement {
        let theme = cx.theme();
        let density = cx.density();
        let says = match self.conflicts.deletes_file() {
            true => "Deletes the file",
            false => "Deleted the file",
        };
        div()
            .debug_selector(|| format!("deleted-side:{says}"))
            .flex()
            .items_center()
            .h(density.code.line_height)
            .pl(DiffRow::CONTENT_START)
            .font_family(theme.fonts.ui.clone())
            .typeset(density.small)
            .text_color(theme.colors.text_faint)
            .child(says)
            .into_any_element()
    }

    /// The line the deleted side's pane shows in place of the file.
    pub(super) fn render_deleted_note(&self, side: ConflictSide, cx: &App) -> AnyElement {
        let theme = cx.theme();
        let density = cx.density();
        div()
            .flex()
            .items_center()
            .h(density.code.line_height)
            .pl_3()
            .bg(theme.colors.surface_panel)
            .font_family(theme.fonts.ui.clone())
            .typeset(density.small)
            .text_color(theme.colors.text_faint)
            .child(self.deleted_on(side))
            .into_any_element()
    }
}

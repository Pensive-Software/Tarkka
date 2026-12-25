//! A conflicted file that one side deleted and the other kept.

use components::DiffRow;
use gpui::{AnyElement, App, SharedString, div, prelude::*};
use model::ConflictSide;
use theme::{ActiveTheme, Typeset};

use super::Editor;

impl Editor {
    /// `None` until the sides are read, or when neither deleted the file.
    pub fn deleted_side(&self, cx: &App) -> Option<ConflictSide> {
        self.conflicts
            .conflicted()
            .then(|| self.panes.deleted_side(cx))
            .flatten()
    }

    /// Such as "Deleted on master". Names the branch, a commit's short SHA, or the side itself when
    /// Git isn't partway through anything.
    pub fn deleted_on(&self, side: ConflictSide) -> SharedString {
        let name = match side {
            ConflictSide::Ours => "ours",
            _ => "theirs",
        };
        let place = self.panes.place(side).map_or(name, |place| place.as_ref());
        format!("Deleted on {place}").into()
    }

    /// True with edits that aren't saved, or with a file on disk other than the side that kept it.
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

    /// Shows inline in place of the deleted side's lines.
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

    /// Shows in the deleted side's pane in place of the file.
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

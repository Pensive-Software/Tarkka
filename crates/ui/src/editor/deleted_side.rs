//! A conflicted file that one side deleted and the other kept: which side deleted it and where,
//! the line its empty pane shows, and whether deleting the file too would lose work Git has no
//! copy of.

use gpui::{AnyElement, App, SharedString, div, prelude::*};
use model::{ConflictSide, DocumentSide};
use theme::{ActiveTheme, Typeset};

use super::Editor;

impl Editor {
    /// The side that deleted the conflicted file, once its sides are read, when the other kept it.
    pub fn deleted_side(&self, cx: &App) -> Option<ConflictSide> {
        let sides = self
            .panes
            .sides
            .as_ref()
            .filter(|_| self.conflicted)?
            .read(cx);
        let present = |side| sides.source_snapshot(side).present;
        match (present(DocumentSide::Base), present(DocumentSide::New)) {
            (true, false) => Some(ConflictSide::Theirs),
            (false, true) => Some(ConflictSide::Ours),
            _ => None,
        }
    }

    /// Where `side` deleted the file, such as "Deleted on master": a branch's name, a commit's
    /// short SHA, or the side's own name when Git isn't partway through anything.
    pub fn deleted_on(&self, side: ConflictSide) -> SharedString {
        let (index, name) = match side {
            ConflictSide::Ours => (0, "ours"),
            _ => (1, "theirs"),
        };
        let place = self.panes.places.as_ref().map(|places| &places[index]);
        let place = place.filter(|place| !place.is_empty());
        format!("Deleted on {}", place.map_or(name, |place| place.as_ref())).into()
    }

    /// Whether deleting the file would lose work Git has no copy of: edits that aren't saved,
    /// or a file on disk other than the side that kept it.
    pub fn deleting_loses_work(&self, cx: &App) -> bool {
        let (Some(document), Some(sides), Some(deleted)) = (
            self.document.as_ref(),
            self.panes.sides.as_ref(),
            self.deleted_side(cx),
        ) else {
            return false;
        };
        let (document, sides) = (document.read(cx), sides.read(cx));
        let kept = match deleted {
            ConflictSide::Ours => sides.text().clone(),
            _ => sides.base_snapshot().rope().clone(),
        };
        document.is_dirty() || *document.text() != kept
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

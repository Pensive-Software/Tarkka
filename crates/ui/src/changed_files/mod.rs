//! The list of changed files that the Changes panel, the conflict screen and code review share: flat
//! or as a tree, whose folders open and close as reading moves through them.

pub(crate) mod layout;
pub(crate) mod outline;

use components::ListRow;
use gpui::{App, Div, ElementId, div, prelude::*};
use theme::{ActiveTheme, ColorRole, Typeset};

pub(crate) use self::{
    layout::FileLayout,
    outline::{Entry, Folder, Row, Toggled},
};

/// The row for `folder`. A closed one says how much is in it, with [`count`].
pub(crate) fn folder_row(id: impl Into<ElementId>, folder: &Folder, open: bool) -> ListRow {
    ListRow::new(id, folder.name.clone())
        .narrow()
        .depth(folder.depth)
        .disclosure(open)
        .muted()
}

/// A number at the end of a row.
pub(crate) fn count(count: usize, color: ColorRole, cx: &App) -> Div {
    div()
        .typeset(cx.density().small)
        .text_color(color(&cx.theme().colors))
        .child(count.to_string())
}

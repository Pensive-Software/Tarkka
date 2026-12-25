//! The list of changed files that the Changes panel and code review share: flat or as a tree, whose
//! folders open and close as reading moves through them.

pub(crate) mod layout;
pub(crate) mod outline;

use components::ListRow;
use gpui::{App, ElementId, div, prelude::*};
use theme::{ActiveTheme, Typeset};

pub(crate) use self::{
    layout::FileLayout,
    outline::{Entry, Folder, Toggled},
};

/// The row for `folder`, which says how many files are in it while it's closed.
pub(crate) fn folder_row(
    id: impl Into<ElementId>,
    folder: &Folder,
    open: bool,
    cx: &App,
) -> ListRow {
    ListRow::new(id, folder.name.clone())
        .narrow()
        .depth(folder.depth)
        .disclosure(open)
        .muted()
        .when(!open, |row| {
            row.trailing(
                div()
                    .typeset(cx.density().small)
                    .text_color(cx.theme().colors.text_muted)
                    .child(folder.files.len().to_string()),
            )
        })
}

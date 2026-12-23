//! What mocks do to the Files panel, as if a person had.

use gpui::{Context, Pixels, Point, Window};

use super::{FilesPanel, new_file::CreateFile};

impl FilesPanel {
    pub(crate) fn set_file_filter(&mut self, text: &str, cx: &mut Context<Self>) {
        self.filter
            .update(cx, |input, cx| input.set_text(text.to_string(), cx));
    }

    /// Opens the menu on the row at `path` with `highlighted` filled, as if it had been
    /// right-clicked at `position` in the window.
    pub(crate) fn show_tree_menu(
        &mut self,
        path: &str,
        folder: bool,
        position: Point<Pixels>,
        highlighted: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_tree_menu(path.into(), folder, position, window, cx);
        self.menu.highlight(highlighted);
    }

    /// Types `name` in the row a new file is being named in, as if it had just been typed.
    pub(crate) fn name_new_file(&mut self, name: &str, cx: &mut Context<Self>) {
        if let Some(row) = &self.new_file {
            row.input
                .update(cx, |input, cx| input.set_text(name.to_string(), cx));
        }
    }

    /// Names the new file `name` and presses Enter once the name has been typed, as a person
    /// would.
    pub(crate) fn create_new_file(
        &mut self,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.name_new_file(name, cx);
        cx.defer_in(window, |this, window, cx| {
            this.create_file(&CreateFile, window, cx)
        });
    }
}

//! What mocks do to the Files panel, as if a person had.

use gpui::{Context, Pixels, Point, Window};

use super::{FilesPanel, new_file::CreateFile};

impl FilesPanel {
    pub(crate) fn set_file_filter(&mut self, text: &str, cx: &mut Context<Self>) {
        self.filter
            .update(cx, |input, cx| input.set_text(text.to_string(), cx));
    }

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

    pub(crate) fn name_new_file(&mut self, name: &str, cx: &mut Context<Self>) {
        if let Some(row) = &self.new_file {
            row.input
                .update(cx, |input, cx| input.set_text(name.to_string(), cx));
        }
    }

    /// Waits until the name has been typed before pressing Enter, as a person would.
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

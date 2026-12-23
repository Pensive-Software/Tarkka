use gpui::Context;

use super::PaletteView;

impl PaletteView {
    /// Selects the row at `index`, as the arrow keys would.
    pub(crate) fn select(&mut self, index: usize) {
        self.selected = index;
    }

    /// Shows the row at `index` deleting what it names, as when Git is still at it.
    pub(crate) fn show_deleting(&mut self, index: usize, cx: &mut Context<Self>) {
        let row = self.item(index, cx);
        let deletion = row.and_then(|item| self.deletion(&item.action, cx));
        let operation = deletion.and_then(|it| it.operation(self.projects.read(cx)));
        if let Some(operation) = operation {
            (self.projects).update(cx, |projects, _| projects.show_running(operation));
        }
    }
}

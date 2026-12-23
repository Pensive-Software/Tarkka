use gpui::Task;
use model::Notice;

use super::ControlNotice;

impl<C: Copy + PartialEq + 'static> ControlNotice<C> {
    /// Shows `notice` on `control` until something replaces it, for a mock to hold still.
    pub(crate) fn show_lasting(&mut self, control: C, notice: Notice) {
        self.hold(control, notice, Task::ready(()));
    }
}

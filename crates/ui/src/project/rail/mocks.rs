use gpui::AnyView;

use super::PanelRail;

impl PanelRail {
    /// Gives Pull requests something to show.
    pub(in crate::project) fn set_pull_requests(&mut self, panel: AnyView) {
        self.pull_requests_panel = Some(panel);
    }
}

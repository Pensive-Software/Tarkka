use gpui::AnyView;

use super::PanelRail;

impl PanelRail {
    pub(in crate::project) fn set_pull_requests(&mut self, panel: AnyView) {
        self.pull_requests_panel = Some(panel);
    }
}

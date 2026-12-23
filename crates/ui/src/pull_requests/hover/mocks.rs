use super::{Hovered, Page, Spot};

impl Page {
    /// Shows what the pointer on `spot` would.
    pub(in crate::pull_requests) fn show_hovered(&mut self, spot: Spot) {
        if let Spot::Title(row) | Spot::Reviews(row) | Spot::Stack(row) = spot {
            self.hovered_row = Some(row);
        }
        self.hovered = Some(Hovered {
            spot,
            above: false,
            on_card: false,
            leaving: None,
        });
    }
}

//! How much room the page has, and so which words around it give way.

use gpui::Window;
use theme::{Dp, dp};

use super::ReadingView;

const TIGHT: Dp = dp(560.);
const LEAST: Dp = dp(440.);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Room {
    /// For little more than names, as in the smallest window with a panel open.
    Least,
    Tight,
    Plenty,
}

impl ReadingView {
    pub(super) fn room(&self, window: &Window) -> Room {
        let Some(bounds) = self.bounds.get() else {
            return Room::Plenty;
        };
        let (width, rem) = (bounds.size.width, window.rem_size());
        if width < LEAST.to_pixels(rem) {
            Room::Least
        } else if width < TIGHT.to_pixels(rem) {
            Room::Tight
        } else {
            Room::Plenty
        }
    }
}

//! How a thread shows on the page: whether it's open, which parts of it someone turned, and how
//! tall that makes it.

use std::collections::BTreeSet;

use components::{Part, Said};
use gpui::{Pixels, SharedString};

use super::measure::Measured;
use crate::written::Written;

/// What a thread's height depends on besides the thread itself. When any of this changes, the card
/// has to be measured again.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Drawn {
    pub page: Measured,
    pub has_reply_box: bool,
}

impl From<Measured> for Drawn {
    fn from(page: Measured) -> Self {
        Self {
            page,
            has_reply_box: false,
        }
    }
}

pub(super) struct ThreadState {
    open: bool,
    /// Which comment each part is in, and the part.
    turned: BTreeSet<(usize, Part)>,
    /// The height when it was last measured, and what it was measured with. `None` once the thread
    /// has changed.
    height: Option<(Drawn, Pixels)>,
}

impl ThreadState {
    pub fn new(open: bool) -> Self {
        Self {
            open,
            turned: BTreeSet::new(),
            height: None,
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn toggle(&mut self) {
        self.set_open(!self.open);
    }

    pub fn set_open(&mut self, open: bool) {
        self.open = open;
        self.height = None;
    }

    /// Opens a part that was closed, or closes one that was open.
    pub fn turn(&mut self, part: (usize, Part)) {
        if !self.turned.remove(&part) {
            self.turned.insert(part);
        }
        self.height = None;
    }

    /// What's written in it changed, so it may be taller or shorter.
    pub fn rewritten(&mut self) {
        self.height = None;
    }

    pub fn is_measured(&self, from: impl Into<Drawn>) -> bool {
        self.height.is_some_and(|(known, _)| known == from.into())
    }

    pub fn measure(&mut self, from: impl Into<Drawn>, height: Pixels) {
        self.height = Some((from.into(), height));
    }

    /// Nothing until it's measured.
    pub fn height(&self) -> Pixels {
        self.height.map_or(Pixels::ZERO, |(_, height)| height)
    }

    /// The comment at `index` as it shows.
    pub fn said(&self, index: usize, author: impl Into<SharedString>, written: &Written) -> Said {
        let turned = self.turned.iter().filter(|(of, _)| *of == index);
        Said::new(author, written.document.clone())
            .look(written.look.clone())
            .images(written.images.clone())
            .turned(turned.map(|(_, part)| *part).collect())
    }
}

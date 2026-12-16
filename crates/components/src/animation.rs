//! Pieces the components' animations share.

use std::time::Duration;

use gpui::{Length, Styled};

/// How far `elapsed` is through the part of a motion that starts at `since` and lasts `over`,
/// from 0 to 1.
pub(crate) fn phase(elapsed: Duration, since: Duration, over: Duration) -> f32 {
    (elapsed.saturating_sub(since).as_secs_f32() / over.as_secs_f32()).min(1.)
}

/// A size an animation sets only while it runs. Once it's done the element keeps its own, so it
/// still fits content that changes later.
pub(crate) trait SizedWhile: Styled + Sized {
    fn w_while(self, moving: bool, width: impl Clone + Into<Length>) -> Self {
        if moving { self.w(width) } else { self }
    }

    fn h_while(self, moving: bool, height: impl Clone + Into<Length>) -> Self {
        if moving { self.h(height) } else { self }
    }
}

impl<E: Styled> SizedWhile for E {}

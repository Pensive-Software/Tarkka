//! A slide or a fade under way in a view, which ends by itself.

use std::time::Duration;

use gpui::{Context, Task};

use crate::clear_after;

pub(crate) struct Slide<T = ()> {
    under_way: Option<(T, Task<()>)>,
    /// Counts the slides, so each one's animation starts over.
    count: usize,
}

impl<T> Default for Slide<T> {
    fn default() -> Self {
        Self {
            under_way: None,
            count: 0,
        }
    }
}

impl<T: Copy + 'static> Slide<T> {
    /// Replaces any slide under way. `slot` finds this one on the view once it's over.
    pub fn start<V: 'static>(
        &mut self,
        from: T,
        lasts: Duration,
        slot: fn(&mut V) -> &mut Self,
        cx: &mut Context<V>,
    ) {
        let over = clear_after(lasts, move |view| slot(view).stop(), cx);
        self.under_way = Some((from, over));
        self.count += 1;
    }

    pub fn stop(&mut self) {
        self.under_way = None;
    }

    /// What the slide under way starts from.
    pub fn from(&self) -> Option<T> {
        self.under_way.as_ref().map(|(from, _)| *from)
    }

    pub fn start_mut(&mut self) -> Option<&mut T> {
        self.under_way.as_mut().map(|(from, _)| from)
    }

    /// Names the animation of the slide under way.
    pub fn nth(&self) -> Option<usize> {
        self.under_way.as_ref().map(|_| self.count)
    }
}

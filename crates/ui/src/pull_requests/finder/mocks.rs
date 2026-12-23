use std::time::SystemTime;

use super::{Finder, Kind, Place};
use crate::pull_requests::{filter::Filter, look::Look};

impl Finder {
    /// Adds a filter as if the person had saved it.
    pub fn keep(&mut self, name: &'static str, look: Look, filter: Filter) -> Place {
        let id = self.add(Kind::Own, name.into(), look.color, filter);
        self.entries.last_mut().expect("it was just added").icon = Some(look.icon);
        Place::Filter(id)
    }

    /// Says GitHub can't be reached since the list was read at `read`.
    pub fn lose_connection(&mut self, read: SystemTime) {
        self.stale = Some(read);
    }
}

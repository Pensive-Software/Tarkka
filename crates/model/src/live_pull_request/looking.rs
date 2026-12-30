//! Reading the pull request again while the forge works out whether it conflicts. GitHub only starts
//! on that once someone asks, and takes a few seconds.

use std::{rc::Rc, time::Duration};

use gpui::{Context, Task};

use super::LivePullRequest;
use crate::Mergeable;

const LOOK_AGAIN_AFTER: Duration = Duration::from_secs(3);
/// GitHub never works it out for some, such as one on top of another that conflicts.
const MOST_LOOKS: usize = 3;

#[derive(Default)]
pub(super) struct Looking {
    /// How often it was read again since the forge last knew, or a page last opened.
    looks: usize,
    _next: Option<Task<()>>,
}

/// A page that shows the pull request has one of these for as long as it does.
#[derive(Clone, Default)]
pub struct OnPage(Rc<()>);

impl LivePullRequest {
    /// Have it for as long as a page shows the pull request. Without any, it stops looking, and each
    /// new one has it look again.
    pub fn on_page(&mut self) -> OnPage {
        self.looking.looks = 0;
        self.pages.clone()
    }

    /// Call it once something was read.
    pub(super) fn keep_looking(&mut self, cx: &mut Context<Self>) {
        let mergeable = self.known.full().and_then(|full| full.mergeable);
        if mergeable != Some(Mergeable::Unknown) {
            self.looking = Looking::default();
        } else if self.looking.looks < MOST_LOOKS {
            self.looking.looks += 1;
            self.looking._next = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(LOOK_AGAIN_AFTER).await;
                this.update(cx, |this, cx| match Rc::strong_count(&this.pages.0) {
                    1 => this.looking = Looking::default(),
                    _ => this.refresh(cx),
                })
                .ok();
            }));
        }
    }
}

#[cfg(test)]
mod tests;
